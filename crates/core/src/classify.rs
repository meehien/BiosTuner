//! What an entry of the catalogue is, told from the catalogue itself. The setup forms hold more than settings:
//!
//! - Slots the firmware fills while the setup screen runs. Their name in the image is a placeholder ("N/A"), and the
//!   forms hide a row, or the rows that belong to it, while a nameless key field is 0. A slot is not used while its
//!   key is 0 (DIMM Fit Pro: the setting to tune; USB Configuration: the storage device is there).
//! - Real settings with a placeholder name, which get a real one here.
//! - Data of the firmware: entries without a name (detected hardware, flags that show or hide a menu, results), patterns
//!   it makes rows from ("Boot Option #%d") and flags the forms hide by their own value. The setup screen never
//!   offers them, so they are not shown.
//!
//! `classify` runs on every catalogue that is read or made. Running it again changes nothing.

use std::collections::HashMap;

use serde_json::Value;

use crate::catalog::{Catalog, Cond, Item};

/// Names of settings whose field says what they are but whose prompt does not: start of the field, name ("{n}" is the
/// number at the end of the field).
const NAMES: &[(&str, &str)] = &[("UsbEmu", "USB storage device {n}: emulation type")];

/// A name that stands for "the firmware fills this in".
fn is_placeholder(name: &str) -> bool {
    matches!(name.trim().to_ascii_lowercase().as_str(), "n/a" | "invalidid")
}

/// A pattern the firmware makes rows from ("Boot Option #%d").
fn is_template(name: &str) -> bool {
    ["%d", "%s", "%x"].iter().any(|p| name.contains(p))
}

/// The help says that the CPU is changed for good.
fn is_permanent(help: &str) -> bool {
    help.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| w == "fuse" || w == "permanently")
}

/// The array element a field is in ("OcmrAutoTuneitem[3]." of "OcmrAutoTuneitem[3].QuestionId") and its index.
fn element(field: &str) -> Option<(&str, usize)> {
    let open = field.find('[')?;
    let close = open + field[open..].find("].")?;
    Some((&field[..close + 2], field[open + 1..close].parse().ok()?))
}

/// The conditions that hide an entry.
fn hiding(c: &[Cond]) -> impl Iterator<Item = &Cond> {
    c.iter().filter(|c| c.t != "grayout")
}

/// The ids a hiding condition compares with 0 (["eq", id, 0]) such that 0 hides the entry: the comparison alone, or
/// comparisons joined by "or".
fn hidden_at_zero(c: &Cond) -> Vec<&str> {
    let op = |v: &Value| v.get(0).and_then(|o| o.as_str()).unwrap_or_default().to_string();
    if !c.e.iter().all(|v| matches!(op(v).as_str(), "eq" | "or")) {
        return vec![];
    }
    c.e.iter().filter(|v| op(v) == "eq" && v.get(2).and_then(|x| x.as_u64()) == Some(0)).filter_map(|v| v.get(1)?.as_str()).collect()
}

/// A flag the forms hide unless it has one value of its own: [["eq", itself, value], ["not"]].
fn hides_itself(it: &Item) -> bool {
    hiding(&it.cond).any(|c| match c.e.as_slice() {
        [a, b] => {
            a.get(0).and_then(|o| o.as_str()) == Some("eq") && a.get(1).and_then(|i| i.as_str()) == Some(it.id.as_str()) && b.get(0).and_then(|o| o.as_str()) == Some("not")
        }
        _ => false,
    })
}

fn page_title(cat: &Catalog, it: &Item) -> String {
    it.form.as_deref().and_then(|f| cat.forms.iter().find(|x| x.id == f)).and_then(|f| f.title.clone()).unwrap_or_default().trim().to_string()
}

/// "DIMM Fit Pro slot 3": the page and the place in the array.
fn slot_name(cat: &Catalog, it: &Item) -> Option<String> {
    let (_, n) = element(it.field.as_deref()?)?;
    Some(format!("{} slot {}", page_title(cat, it), n + 1))
}

/// A name for a setting called N/A: from its field, else the first sentence of its help with the field's number.
fn real_name(it: &Item) -> Option<String> {
    let field = it.field.as_deref().unwrap_or_default();
    let stem = field.trim_end_matches(|c: char| c.is_ascii_digit());
    let n = &field[stem.len()..];
    if let Some((_, name)) = NAMES.iter().find(|(f, _)| *f == stem) {
        return Some(name.replace("{n}", n).to_string());
    }
    let first = it.help.split(". ").next().unwrap_or_default().trim().trim_end_matches('.');
    (!first.is_empty() && !is_placeholder(first)).then(|| if n.is_empty() { first.to_string() } else { format!("{first} {n}") })
}

/// Marks the firmware's data and the slots, and names the settings the image calls N/A.
pub fn classify(cat: &mut Catalog) {
    let nameless: std::collections::HashSet<String> = cat.items.iter().filter(|i| i.prompt.trim().is_empty()).map(|i| i.id.clone()).collect();
    // Per array element, the nameless key at which 0 hides one of its rows.
    let mut keys: HashMap<(Option<String>, String), String> = HashMap::new();
    for i in &cat.items {
        if let Some((e, _)) = i.field.as_deref().and_then(element)
            && let Some(k) = hiding(&i.cond).flat_map(hidden_at_zero).find(|k| nameless.contains(*k))
        {
            keys.entry((i.store.clone(), e.to_string())).or_insert_with(|| k.to_string());
        }
    }
    for k in 0..cat.items.len() {
        let it = &cat.items[k];
        if nameless.contains(&it.id) || is_template(&it.prompt) || hides_itself(it) {
            cat.items[k].internal = true;
            continue;
        }
        let of_element = it.field.as_deref().and_then(element).and_then(|(e, _)| keys.get(&(it.store.clone(), e.to_string()))).cloned();
        let placeholder = is_placeholder(&it.prompt);
        let own = || hiding(&it.cond).flat_map(hidden_at_zero).find(|k| nameless.contains(*k)).map(String::from);
        let key = if of_element.is_some() { of_element.clone() } else if placeholder { own() } else { None };
        let name = if !placeholder {
            None
        } else if of_element.is_some() {
            slot_name(cat, it)
        } else {
            real_name(it)
        };
        let options = named_options(it);
        let it = &mut cat.items[k];
        it.permanent = is_permanent(&it.help);
        if key.is_some() {
            it.unused_if_zero = key;
        }
        if let Some(o) = options {
            it.options = o;
        }
        // A help text that is a placeholder says nothing.
        if is_placeholder(&it.help) {
            it.help.clear();
        }
        match name {
            Some(n) => it.prompt = n,
            // Nothing in the image says what it is.
            None if placeholder => it.internal = true,
            None => {}
        }
    }
    mark_never_shown(cat);
}

/// Marks the pages and settings the BIOS shows for no value of any setting: a condition of their own, or of a page
/// above, that is constant. A setting is left unmarked when the BIOS shows it elsewhere: the same field on another
/// page, or the same name on the same page (the number behind an ASUS text field).
fn mark_never_shown(cat: &mut Catalog) {
    let at: HashMap<&str, usize> = cat.forms.iter().enumerate().map(|(k, f)| (f.id.as_str(), k)).collect();
    let page: Vec<bool> = (0..cat.forms.len())
        .map(|k| {
            let (mut f, mut seen) = (Some(k), std::collections::HashSet::new());
            while let Some(k) = f.filter(|k| seen.insert(*k)) {
                if crate::cond::never_shown(&cat.forms[k].cond) {
                    return true;
                }
                f = cat.forms[k].parent.as_deref().and_then(|p| at.get(p)).copied();
            }
            false
        })
        .collect();
    let hidden: Vec<bool> = cat.items.iter().map(|i| crate::cond::never_shown(&i.cond) || i.form.as_deref().and_then(|f| at.get(f)).is_some_and(|k| page[*k])).collect();
    let field = |i: &Item| Some((i.store.clone()?, i.offset?));
    let name = |i: &Item| (i.form.clone(), i.prompt.trim_matches([' ', '-']).to_lowercase());
    let shown = || cat.items.iter().zip(&hidden).filter(|(i, h)| !**h && !i.internal).map(|(i, _)| i);
    let fields: std::collections::HashSet<_> = shown().filter_map(field).collect();
    let names: std::collections::HashSet<_> = shown().map(name).collect();
    let marks: Vec<bool> =
        cat.items.iter().zip(&hidden).map(|(i, h)| *h && !i.internal && i.unused_if_zero.is_none() && !field(i).is_some_and(|f| fields.contains(&f)) && !names.contains(&name(i))).collect();
    for (i, m) in cat.items.iter_mut().zip(marks) {
        i.never_shown = m;
    }
    for (f, m) in cat.forms.iter_mut().zip(page) {
        f.never_shown = m;
    }
}

/// A choice whose options are all placeholders or empty (a list the firmware fills, e.g. the drives): numbered.
fn named_options(it: &Item) -> Option<Vec<Value>> {
    let blank = |o: &Value| o.get(1).and_then(|l| l.as_str()).is_some_and(|l| l.trim().is_empty() || is_placeholder(l));
    if it.options.len() < 2 || !it.options.iter().all(blank) {
        return None;
    }
    let mut out = it.options.clone();
    for (n, o) in out.iter_mut().enumerate() {
        o[1] = Value::String(format!("{} {}", it.prompt.trim(), n + 1));
    }
    Some(out)
}

/// The setting a used slot is for, when every field of the slot agrees on it: QuestionId is a setting of the same
/// formset, and it lies in the slot's store at OcmrTimingOffset with OcmrTimingSize bytes.
fn slot_setting<'a>(cat: &'a Catalog, it: &Item, get: &dyn Fn(&str) -> Option<u64>) -> Option<&'a Item> {
    let (e, _) = element(it.field.as_deref()?)?;
    let val = |f: &str| {
        let name = format!("{e}{f}");
        cat.items.iter().find(|i| i.store == it.store && i.field.as_deref() == Some(name.as_str())).and_then(|i| get(&i.id))
    };
    let (q, off, size) = (val("QuestionId")?, val("OcmrTimingOffset")?, val("OcmrTimingSize")?);
    let id = format!("{}/0x{q:X}", it.id.split('/').next()?);
    cat.item(&id).filter(|s| q != 0 && s.store == it.store && s.offset.map(u64::from) == Some(off) && u64::from(s.size) == size && !s.prompt.trim().is_empty())
}

/// The name to show: a used slot also has the name of the setting it is for.
pub fn shown_name(cat: &Catalog, it: &Item, get: &dyn Fn(&str) -> Option<u64>) -> String {
    if it.unused_if_zero.is_some()
        && slot_name(cat, it).as_deref() == Some(it.prompt.as_str())
        && let Some(s) = slot_setting(cat, it, get)
    {
        return format!("{}: {}", it.prompt, s.prompt.trim());
    }
    it.prompt.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cond::item_visibility;

    fn vis(c: &Catalog, id: &str, vals: &[(&str, u64)]) -> crate::cond::Visibility {
        item_visibility(c.item(id).unwrap(), &|i| vals.iter().find(|v| v.0 == i).map(|v| v.1))
    }

    /// Every built-in catalogue: no setting is left without a name, and no other entry changed its class.
    #[test]
    fn nothing_is_called_na() {
        for v in Catalog::versions() {
            let c = Catalog::builtin_for(v).unwrap();
            for i in c.items.iter().filter(|i| !i.internal) {
                assert!(!i.prompt.trim().is_empty() && !is_placeholder(&i.prompt) && !is_template(&i.prompt), "{v}: {} has no name", i.id);
                assert!(!is_placeholder(&i.help), "{v}: {} has a placeholder as help", i.id);
                assert!(named_options(i).is_none(), "{v}: {} has options without a name", i.id);
            }
            let n = |p: &dyn Fn(&Item) -> bool| c.items.iter().filter(|i| p(i)).count();
            assert_eq!(n(&|i| i.internal), 326 + 3 + 3, "{v}: nameless entries, self-hiding flags and templates");
            assert_eq!(n(&|i| i.prompt.starts_with("DIMM Fit Pro slot ")), 20, "{v}");
            assert_eq!(n(&|i| i.prompt.starts_with("USB storage device ")), 32, "{v}");
            // The slots with their two step fields each, and the USB devices.
            assert_eq!(n(&|i| i.unused_if_zero.is_some()), 20 * 3 + 32, "{v}");
            let mut again = c.clone();
            classify(&mut again);
            assert_eq!(serde_json::to_value(&c).unwrap(), serde_json::to_value(&again).unwrap(), "{v}: a second run changes nothing");
        }
    }

    #[test]
    fn slots_are_used_when_their_key_is_set() {
        let c = Catalog::builtin();
        let slot = c.items.iter().find(|i| i.prompt == "DIMM Fit Pro slot 1").unwrap();
        let key = slot.unused_if_zero.clone().unwrap();
        let v = vis(&c, &slot.id, &[(&key, 0)]);
        assert!(v.hidden && v.unused);
        let v = vis(&c, &slot.id, &[(&key, 5)]);
        assert!(!v.hidden && !v.unused);
        // Named after its setting only when id, offset and size all agree.
        let tcl = c.items.iter().find(|i| i.store == slot.store && i.kind == "numeric" && i.prompt.trim() == "Tcl").unwrap();
        let q = u64::from_str_radix(tcl.id.split("0x").nth(1).unwrap(), 16).unwrap();
        let (e, _) = element(slot.field.as_deref().unwrap()).unwrap();
        let name = |off: u64| {
            let id = |f: &str| c.items.iter().find(|i| i.field.as_deref() == Some(&format!("{e}{f}"))).unwrap().id.clone();
            let vals = [(id("QuestionId"), q), (id("OcmrTimingOffset"), off), (id("OcmrTimingSize"), tcl.size as u64)];
            shown_name(&c, slot, &|i| vals.iter().find(|v| v.0 == i).map(|v| v.1))
        };
        assert_eq!(name(tcl.offset.unwrap() as u64), "DIMM Fit Pro slot 1: Tcl");
        assert_eq!(name(tcl.offset.unwrap() as u64 + 1), "DIMM Fit Pro slot 1");
    }

    #[test]
    fn usb_devices() {
        let c = Catalog::builtin();
        let d = c.items.iter().find(|i| i.field.as_deref() == Some("UsbEmu1")).unwrap();
        assert_eq!(d.prompt, "USB storage device 1: emulation type");
        let key = d.unused_if_zero.clone().unwrap();
        assert!(vis(&c, &d.id, &[("setup/0x338", 1), (&key, 0)]).unused);
        let v = vis(&c, &d.id, &[("setup/0x338", 1), (&key, 1)]);
        assert!(!v.hidden && !v.unused);
    }

    /// Marked settings are hidden for every value; the ones the BIOS shows under a twin are not marked.
    #[test]
    fn never_shown_settings() {
        for v in Catalog::versions() {
            let c = Catalog::builtin_for(v).unwrap();
            let by = |p: &str, form: &str| {
                c.items.iter().filter(|i| i.prompt.trim_matches([' ', '-']) == p && i.form.as_deref() == Some(form)).map(|i| i.never_shown).collect::<Vec<_>>()
            };
            // The number behind the text field the BIOS shows.
            assert_eq!(by("BCLK Frequency", "setup/0x2714"), [false, false], "{v}");
            // Hidden by SuppressIf TRUE on the page itself.
            // Its namesake in AMD Overclocking is another setting, which the BIOS shows.
            let nitro: Vec<_> = c.items.iter().filter(|i| i.prompt.trim() == "DDR5 Nitro Mode").map(|i| (i.id.starts_with("aod/"), i.never_shown)).collect();
            assert!(nitro.contains(&(false, true)) && nitro.contains(&(true, false)), "{v}: {nitro:?}");
            // A second copy of a control that is on the page.
            assert_eq!(by("VRM Heatsink Fan Q-Fan Control", "setup/0x2768"), [false, false], "{v}");
            // Two links lead to it, and only the first is never shown.
            let hdd = c.forms.iter().find(|f| f.title.as_deref() == Some("HDD Password")).unwrap();
            assert!(!hdd.never_shown, "{v}");
            let acpi = c.forms.iter().find(|f| f.title.as_deref() == Some("ACPI Settings")).unwrap();
            assert!(acpi.never_shown, "{v}");
            // Nothing the app lists without the hidden settings is marked, whatever the values.
            for x in [0u64, 1, 2, 255] {
                for i in c.items.iter().filter(|i| i.never_shown) {
                    let own = item_visibility(i, &|_| Some(x)).hidden;
                    let page = i.form.as_deref().and_then(|f| c.forms.iter().find(|p| p.id == f)).is_some_and(|p| p.never_shown);
                    assert!(own || page, "{v}: {} is shown when every setting is {x}", i.id);
                }
            }
        }
    }

    /// The firmware's own data stays hidden whatever its value.
    #[test]
    fn internal_is_always_hidden() {
        let c = Catalog::builtin();
        for p in ["Combo CBS", "NewRecordOffset", "Opcache grayout flag"] {
            let i = c.items.iter().find(|i| i.prompt == p).unwrap();
            for v in [0, 2, 255] {
                assert!(vis(&c, &i.id, &[(&i.id, v)]).hidden, "{p} = {v}");
            }
        }
    }
}
