//! What to look at before a profile is saved. The setup forms have no rules between two values (no NoSubmitIf or
//! InconsistentIf), so nothing in the BIOS warns about these:
//!
//! - a changed setting the BIOS hides with the final values, because the setting that switches it on is off;
//! - the same setting in another menu (Ai Tweaker, AMD Overclocking and AMD CBS keep copies of their own) with
//!   another value;
//! - settings with a callback: changing one in the setup screen runs code of the BIOS, which a profile does not.
//!
//! Only what the values prove is said: a condition on a value Windows cannot read gives no warning.

use serde_json::Value;

use crate::catalog::{Catalog, Cond, Item};
use crate::cond::{decide, item_visibility};

/// The final values: numbers and text fields by id.
pub struct Values<'a> {
    pub number: &'a dyn Fn(&str) -> Option<u64>,
    pub text: &'a dyn Fn(&str) -> Option<String>,
}

impl Values<'_> {
    fn shown(&self, it: &Item) -> Option<String> {
        if it.kind == "string" { (self.text)(&it.id) } else { (self.number)(&it.id).map(|v| crate::cmo::label(it, v)) }
    }
}

/// The stores that hold copies of the same tuning settings.
const COPIES: &[&str] = &["VARSTORE_OCMR_SETTINGS_NAME", "AodSetupRpl", "AmdSetupRPL"];

fn name(it: &Item) -> &str {
    it.prompt.trim_matches([' ', '-'])
}

/// The page of a setting with the pages above it.
fn page(cat: &Catalog, it: &Item) -> String {
    let (mut t, mut f): (Vec<&str>, _) = (vec![], it.form.as_deref());
    while let Some(x) = f.and_then(|f| cat.forms.iter().find(|x| x.id == f)).filter(|_| t.len() < 12) {
        t.push(x.title.as_deref().unwrap_or_default().trim());
        f = x.parent.as_deref();
    }
    t.retain(|t| !matches!(*t, "Setup" | "AMD Overclocking Option"));
    t.reverse();
    t.join(" › ")
}

/// The conditions that hide a setting now: its own and those of its pages, each true for the values known.
fn hiding<'a>(cat: &'a Catalog, it: &'a Item, v: &Values) -> Vec<&'a Cond> {
    let mut all: Vec<&Cond> = it.cond.iter().collect();
    let (mut f, mut n) = (it.form.as_deref(), 0);
    while let Some(x) = f.and_then(|f| cat.forms.iter().find(|x| x.id == f)).filter(|_| n < 12) {
        all.extend(&x.cond);
        f = x.parent.as_deref();
        n += 1;
    }
    all.into_iter().filter(|c| c.t != "grayout" && decide(&c.e, v.number) == Some(true)).collect()
}

/// The settings with a name a condition looks at.
fn named_in<'a>(cat: &'a Catalog, c: &Cond) -> Vec<&'a Item> {
    let mut out: Vec<&Item> = vec![];
    for id in c.e.iter().filter_map(Value::as_array).flat_map(|a| a.iter().skip(1)).filter_map(Value::as_str) {
        if let Some(i) = cat.item(id).filter(|i| !i.internal)
            && !out.iter().any(|o| o.id == i.id)
        {
            out.push(i);
        }
    }
    out
}

/// The settings whose values make a condition true: without them it is open. When each of several is enough: all.
fn causes<'a>(cat: &'a Catalog, c: &Cond, v: &Values) -> Vec<&'a Item> {
    let all = named_in(cat, c);
    let deciding: Vec<&Item> = all.iter().copied().filter(|i| decide(&c.e, &|id| if id == i.id { None } else { (v.number)(id) }) != Some(true)).collect();
    if deciding.is_empty() { all } else { deciding }
}

/// Two values as the setup shows them mean the same: the same words, or the same number (1.40000 V is 1400 mV).
fn same_value(a: &str, b: &str) -> bool {
    let n = |s: &str| s.split_whitespace().next().and_then(|w| w.trim_end_matches(['X', 'x']).parse::<f64>().ok());
    if let (Some(x), Some(y)) = (n(a), n(b)) {
        return x == y || (x * 1000.0 - y).abs() < 1e-6 || (y * 1000.0 - x).abs() < 1e-6;
    }
    let w = |s: &str| s.trim().to_lowercase().trim_end_matches('d').to_string();
    w(a) == w(b)
}

/// Another copy of a changed setting that is set to something else.
fn other_copy<'a>(cat: &'a Catalog, it: &Item, v: &Values) -> Vec<(&'a Item, String)> {
    let Some(store) = it.store.as_deref().filter(|s| COPIES.contains(s)) else { return vec![] };
    let Some(own) = v.shown(it).filter(|s| !s.trim().eq_ignore_ascii_case("auto")) else { return vec![] };
    let mut out = vec![];
    for other in COPIES.iter().filter(|s| **s != store) {
        let mut same = cat.items.iter().filter(|i| {
            i.store.as_deref() == Some(*other) && !i.internal && !i.never_shown && name(i).eq_ignore_ascii_case(name(it)) && !item_visibility(i, v.number).hidden && hiding(cat, i, v).is_empty()
        });
        // A name used twice in one menu does not say which one is the copy.
        let (Some(i), None) = (same.next(), same.next()) else { continue };
        let at_default = i.default.is_some() && (v.number)(&i.id) == i.default;
        if let Some(s) = v.shown(i).filter(|s| !at_default && !s.trim().is_empty() && !s.trim().eq_ignore_ascii_case("auto") && !same_value(s, &own)) {
            out.push((i, s));
        }
    }
    out
}

/// The warnings for the changed settings with the final values, the ones about single settings first.
pub fn warnings(cat: &Catalog, changed: &[&str], v: &Values) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut say = |s: String| {
        if !out.contains(&s) {
            out.push(s);
        }
    };
    let items: Vec<&Item> = changed.iter().filter_map(|id| cat.item(id)).collect();
    for it in &items {
        if it.never_shown {
            say(format!("{}: the BIOS never shows this setting and may ignore it.", name(it)));
            continue;
        }
        let hidden = hiding(cat, it, v);
        if !hidden.is_empty() {
            let mut why: Vec<&Item> = vec![];
            for i in hidden.iter().flat_map(|c| causes(cat, c, v)) {
                if !why.iter().any(|w| name(w) == name(i)) && i.id != it.id {
                    why.push(i);
                }
            }
            let why: Vec<String> = why.iter().take(2).filter_map(|i| Some(format!("{} is {}", name(i), v.shown(i)?.trim()))).collect();
            let why = if why.is_empty() { "of the hardware or the firmware".to_string() } else { why.join(" and ") };
            say(format!("{}: probably has no effect. The BIOS hides it because {why}.", name(it)));
            continue;
        }
        for (i, s) in other_copy(cat, it, v) {
            say(format!("{}: {} here, but {} in {}.", name(it), v.shown(it).unwrap_or_default().trim(), s.trim(), page(cat, i)));
        }
    }
    let mut code: Vec<&str> = vec![];
    for i in items.iter().filter(|i| i.callback && i.kind != "string") {
        if !code.contains(&name(i)) {
            code.push(name(i));
        }
    }
    if !code.is_empty() {
        let n = code.len();
        let list = format!("{}{}", code[..n.min(3)].join(", "), if n > 3 { format!(" and {} more", n - 3) } else { String::new() });
        say(format!("{list}: changing {} in the BIOS also runs code that a profile skips. Check the page in the BIOS after loading.", if n == 1 { "this" } else { "these" }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// The warnings with every setting at its default except `set`, which are the changes.
    fn warn(cat: &Catalog, set: &[(&str, u64)], changed: &[&str]) -> Vec<String> {
        let mut m: HashMap<&str, u64> = cat.items.iter().filter_map(|i| Some((i.id.as_str(), i.default?))).collect();
        // The firmware sets these for a CPU that can be overclocked.
        m.extend(["setup/0x46D", "setup/0x46F", "aod/0x112", "aod/0x11B"].map(|i| (i, 1)));
        m.extend(set.iter().copied());
        warnings(cat, changed, &Values { number: &|id| m.get(id).copied(), text: &|_| None })
    }

    fn id(cat: &Catalog, store: &str, name: &str) -> String {
        cat.items.iter().find(|i| i.store.as_deref() == Some(store) && i.prompt.trim() == name && !i.never_shown).unwrap_or_else(|| panic!("{name}")).id.clone()
    }

    fn option(cat: &Catalog, id: &str, label: &str) -> u64 {
        cat.item(id).unwrap().option_values().into_iter().find(|o| o.1 == label).unwrap().0
    }

    #[test]
    fn a_setting_whose_switch_is_off() {
        let c = Catalog::builtin();
        let (ppt, pbo, lim) = (id(&c, "AodSetupRpl", "PPT Limit [mW]"), id(&c, "AodSetupRpl", "Precision Boost Overdrive"), id(&c, "AodSetupRpl", "PBO Limits"));
        let w = warn(&c, &[(&ppt, 200_000)], &[&ppt]);
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].starts_with("PPT Limit [mW]: probably has no effect.") && w[0].contains("Precision Boost Overdrive is Auto"), "{w:?}");
        let on = [(ppt.as_str(), 200_000), (&pbo, option(&c, &pbo, "Advanced")), (&lim, option(&c, &lim, "Manual"))];
        // Only the switch that is off is named.
        let off = [(ppt.as_str(), 200_000), (&pbo, option(&c, &pbo, "Disable")), (&lim, option(&c, &lim, "Manual"))];
        let w = warn(&c, &off, &[&ppt]);
        assert!(w.len() == 1 && w[0].contains("Precision Boost Overdrive is Disable.") && !w[0].contains("PBO Limits"), "{w:?}");
        assert!(warn(&c, &on, &[&ppt]).is_empty(), "{:?}", warn(&c, &on, &[&ppt]));
    }

    #[test]
    fn copies_in_two_menus() {
        let c = Catalog::builtin();
        let (ai, aod) = (id(&c, COPIES[0], "Curve Optimizer"), id(&c, COPIES[1], "Curve Optimizer"));
        let pbo = id(&c, COPIES[1], "Precision Boost Overdrive");
        let set = |a: &str, b: &str| [(ai.clone(), option(&c, &ai, a)), (aod.clone(), option(&c, &aod, b)), (pbo.clone(), option(&c, &pbo, "Advanced"))];
        let run = |a, b| {
            let s = set(a, b);
            let s: Vec<(&str, u64)> = s.iter().map(|x| (x.0.as_str(), x.1)).collect();
            warn(&c, &s, &[&aod]).into_iter().filter(|w| w.contains(" here, but ")).collect::<Vec<_>>()
        };
        let w = run("Per Core", "All Cores");
        assert!(w.len() == 1 && w[0].contains("All Cores here, but Per Core in Ai Tweaker"), "{w:?}");
        // The same value, and a copy left on Auto.
        assert!(run("All Cores", "All Cores").is_empty());
        assert!(run("Auto", "All Cores").is_empty());
    }

    #[test]
    fn values_that_mean_the_same() {
        assert!(same_value("1.40000", "1400") && same_value("6000 MHz", "6000 MTs") && same_value("Disable", "Disabled") && same_value("10X", "10"));
        assert!(!same_value("30", "32") && !same_value("Per Core", "All Cores"));
    }

    #[test]
    fn callbacks_are_one_line() {
        let c = Catalog::builtin();
        let i = id(&c, "AmdSetupRPL", "IOMMU");
        let w = warn(&c, &[(&i, 1)], &[&i]);
        assert!(w.iter().filter(|w| w.starts_with("IOMMU: changing this in the BIOS also runs code")).count() == 1, "{w:?}");
        assert!(c.items.iter().filter(|i| i.callback).count() > 400);
    }

    /// What the BIOS file calls permanent is locked: the Anti-rollback page and nothing else.
    #[test]
    fn permanent_settings() {
        for v in Catalog::versions() {
            let c = Catalog::builtin_for(v).unwrap();
            let p: Vec<&Item> = c.items.iter().filter(|i| i.permanent).collect();
            assert_eq!(p.len(), 5, "{v}");
            assert!(p.iter().all(|i| page(&c, i).contains("Anti-rollback")), "{v}");
            assert!(p.iter().any(|i| i.prompt.trim() == "FAR Switch"), "{v}");
        }
    }
}
