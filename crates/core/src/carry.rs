//! Settings across a BIOS update. A flash sets every setting back to its default, and BiosTuner takes a snapshot
//! before it puts the .CAP on the drive. That snapshot is read with the catalogue of its own version; every setting
//! the user changed (shown by the BIOS, not at that version's default) goes to the same setting of the new version,
//! on top of the BIOS as it is now. A setting is the same when it has the same id and prompt, else the same field
//! of the same store, else the same prompt on a page of the same title. A choice keeps its option by name, a number
//! must be in the new range. A setting whose value the new BIOS holds already is left out, so the list has only what
//! the carry-over changes. What cannot go over is listed with the reason.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::catalog::{Catalog, Item};
use crate::cmo::{in_profile, label};
use crate::cond::item_visibility;
use crate::state::{State, put};

/// A setting that went over: its id in the new catalogue and its value as the BIOS shows it.
#[derive(Clone, Debug, Serialize)]
pub struct Carried {
    pub id: String,
    pub prompt: String,
    pub value: String,
}

/// A setting that did not go over: its id in the old catalogue, its value there and why.
#[derive(Clone, Debug, Serialize)]
pub struct Left {
    pub id: String,
    pub prompt: String,
    pub value: String,
    pub why: String,
}

#[derive(Clone, Debug)]
pub struct Carry {
    /// The BIOS now with the carried settings.
    pub state: State,
    pub carried: Vec<Carried>,
    pub left: Vec<Left>,
}

/// The value of an item as the BIOS shows it (option name, number or text).
fn shown(it: &Item, s: &State) -> Option<String> {
    if it.kind == "string" { s.text(it) } else { s.value(it).map(|v| label(it, v)) }
}

/// The item of `new` that is the same setting as `it` of `old`.
fn same_setting<'a>(old: &Catalog, it: &Item, new: &'a Catalog, by_id: &HashMap<&str, &'a Item>) -> Option<&'a Item> {
    if let Some(n) = by_id.get(it.id.as_str())
        && n.prompt.trim() == it.prompt.trim()
        && n.store == it.store
    {
        return Some(n);
    }
    if let Some(f) = &it.field
        && let Some(n) = new.items.iter().find(|n| n.store == it.store && n.field.as_ref() == Some(f))
    {
        return Some(n);
    }
    let title = |c: &Catalog, i: &Item| i.form.as_deref().and_then(|f| c.forms.iter().find(|x| x.id == f)).and_then(|f| f.title.clone());
    let t = title(old, it);
    let mut m = new.items.iter().filter(|n| n.store == it.store && n.kind == it.kind && n.prompt.trim() == it.prompt.trim() && title(new, n) == t);
    match (m.next(), m.next()) {
        (Some(n), None) => Some(n),
        _ => None,
    }
}

/// The settings of `then` (a snapshot read with `old`, its own catalogue) carried onto `now` (the BIOS read with
/// `new`).
pub fn carry(old: &Catalog, then: &State, new: &Catalog, now: &State) -> Carry {
    let mut state = now.clone();
    let (mut carried, mut left) = (Vec::new(), Vec::new());
    let old_idx = old.index();
    let new_idx = new.index();
    let get_then = |id: &str| old_idx.get(id).and_then(|i| then.value(i));
    let mut seen = HashSet::new();
    let mut taken = HashSet::new();
    for it in old.items.iter().filter(|i| in_profile(old, i) && matches!(i.kind.as_str(), "oneof" | "check" | "numeric" | "string")) {
        let vis = item_visibility(it, &get_then);
        if vis.hidden || vis.greyed || it.permanent || !seen.insert((it.store.clone(), it.offset)) {
            continue;
        }
        let Some(value) = shown(it, then) else { continue };
        // A choice holding a value that is none of its options was not chosen in the setup screen (the firmware sets
        // it), so it is no setting of the user.
        if matches!(it.kind.as_str(), "oneof" | "check") && then.value(it).is_some_and(|v| !it.option_values().iter().any(|(o, _)| *o == v)) {
            continue;
        }
        let mut leave = |why: String| left.push(Left { id: it.id.clone(), prompt: it.prompt.trim().to_string(), value: value.clone(), why });
        let target = same_setting(old, it, new, &new_idx);
        // Changed by the user: not the default of the old version (settings without a default: not as the BIOS
        // holds them now).
        let changed = match (it.default, then.value(it)) {
            (Some(d), Some(v)) if it.kind != "string" => v != d,
            _ => target.and_then(|n| shown(n, now)).as_ref() != Some(&value),
        };
        if !changed {
            continue;
        }
        let Some(n) = target else {
            leave(format!("BIOS {} has no such setting", new.bios));
            continue;
        };
        // The new BIOS holds this value already (the firmware sets many AMD CBS values itself at boot): nothing to
        // carry.
        if shown(n, now).as_deref() == Some(value.as_str()) {
            continue;
        }
        if n.kind != it.kind {
            leave(format!("BIOS {} has it as another kind of setting", new.bios));
            continue;
        }
        let Some(data) = n.store.as_ref().and_then(|s| state.stores.get_mut(s)).map(|s| &mut s.data) else {
            leave("its store could not be read from the BIOS".into());
            continue;
        };
        let Some(off) = n.offset else {
            leave("it has no place in its store".into());
            continue;
        };
        if !taken.insert((n.store.clone(), off)) {
            continue;
        }
        let ok = match it.kind.as_str() {
            "string" => {
                let units: Vec<u16> = value.encode_utf16().collect();
                let (o, len) = (off as usize, n.size as usize);
                if (units.len() + 1) * 2 > len || o + len > data.len() {
                    Err(format!("the text is longer than BIOS {} keeps", new.bios))
                } else {
                    data[o..o + len].fill(0);
                    for (k, u) in units.iter().enumerate() {
                        data[o + 2 * k..o + 2 * k + 2].copy_from_slice(&u.to_le_bytes());
                    }
                    Ok(())
                }
            }
            "numeric" => {
                let v = then.value(it).unwrap_or(0);
                if !n.accepts(v) {
                    Err(format!("{v} is outside the range of BIOS {}", new.bios))
                } else if put(data, off, n.size, v) {
                    Ok(())
                } else {
                    Err("outside its store".into())
                }
            }
            _ => match n.option_values().into_iter().find(|(_, l)| l.trim() == value.trim()) {
                None => Err(format!("BIOS {} has no option {value}", new.bios)),
                Some((v, _)) => {
                    if put(data, off, n.size, v) {
                        Ok(())
                    } else {
                        Err("outside its store".into())
                    }
                }
            },
        };
        match ok {
            Ok(()) => carried.push(Carried { id: n.id.clone(), prompt: n.prompt.trim().to_string(), value: value.clone() }),
            Err(why) => leave(why),
        }
    }
    Carry { state, carried, left }
}

/// A snapshot of another BIOS version (in `dir`) carried over to the installed one: the catalogue of its version
/// (built in, or in `catalogues`) and what went over. None for a snapshot of the installed version (`cat`).
pub fn from_snapshot(cat: &Catalog, dir: &std::path::Path, name: &str, now: &State, board: &str, catalogues: Option<&std::path::Path>) -> anyhow::Result<Option<(Catalog, Carry)>> {
    let m = crate::snapshot::list(dir).into_iter().find(|m| m.name == name).ok_or_else(|| anyhow::anyhow!("no snapshot {name}"))?;
    if m.bios == cat.bios {
        return Ok(None);
    }
    let old = Catalog::load_for(&m.bios, board, catalogues).cat;
    if old.bios != m.bios {
        anyhow::bail!(
            "BiosTuner has no settings catalogue of BIOS {}, the version this snapshot was taken on. Download that version once in BIOS update, which makes its catalogue from the file.",
            m.bios
        );
    }
    let then = crate::snapshot::load(&old, dir, name)?;
    let c = carry(&old, &then, cat, now);
    Ok(Some((old, c)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::StoreData;

    fn cat(bios: &str, items: serde_json::Value) -> Catalog {
        Catalog::parse(
            &serde_json::json!({
                "bios": bios, "board": "B",
                "stores": [{"name": "S", "guid": "g", "size": 8, "route": "readonly", "struct": "X"}],
                "forms": [{"id": "f/1", "title": "Page"}],
                "items": items,
            })
            .to_string(),
        )
        .unwrap()
    }

    fn state(bytes: [u8; 8]) -> State {
        let mut s = State::default();
        s.stores.insert("S".into(), StoreData { name: "S".into(), guid: "g".into(), attr: 7, data: bytes.to_vec(), size: 8 });
        s
    }

    /// A choice moves by its field and keeps its option by name; a number outside the new range and a setting the
    /// new version lacks stay behind with the reason; a setting at its default is not carried.
    #[test]
    fn carries_by_field_and_option_name() {
        let old = cat("1", serde_json::json!([
            {"id": "f/0xA", "form": "f/1", "kind": "oneof", "prompt": "Mode", "store": "S", "offset": 0, "size": 1, "options": [[0, "Auto"], [1, "On"], [2, "Off"]], "default": 0, "field": "Mode", "route": "readonly"},
            {"id": "f/0xB", "form": "f/1", "kind": "numeric", "prompt": "Level", "store": "S", "offset": 1, "size": 1, "default": 10, "min": 0, "max": 100, "step": 1, "field": "Level", "route": "readonly"},
            {"id": "f/0xC", "form": "f/1", "kind": "oneof", "prompt": "Gone", "store": "S", "offset": 2, "size": 1, "options": [[0, "No"], [1, "Yes"]], "default": 0, "field": "Gone", "route": "readonly"},
            {"id": "f/0xD", "form": "f/1", "kind": "numeric", "prompt": "Kept", "store": "S", "offset": 4, "size": 1, "default": 3, "min": 0, "max": 9, "step": 1, "field": "Kept", "route": "readonly"}
        ]));
        let new = cat("2", serde_json::json!([
            {"id": "f/0x1A", "form": "f/1", "kind": "oneof", "prompt": "Mode", "store": "S", "offset": 3, "size": 1, "options": [[0, "Auto"], [5, "On"], [6, "Off"]], "default": 0, "field": "Mode", "route": "readonly"},
            {"id": "f/0xB", "form": "f/1", "kind": "numeric", "prompt": "Level", "store": "S", "offset": 1, "size": 1, "default": 10, "min": 0, "max": 50, "step": 1, "field": "Level", "route": "readonly"},
            {"id": "f/0xD", "form": "f/1", "kind": "numeric", "prompt": "Kept", "store": "S", "offset": 4, "size": 1, "default": 5, "min": 0, "max": 9, "step": 1, "field": "Kept", "route": "readonly"}
        ]));
        let then = state([2, 70, 1, 0, 3, 0, 0, 0]);
        let now = state([0, 10, 0, 0, 5, 0, 0, 0]);
        let c = carry(&old, &then, &new, &now);
        assert_eq!(c.carried.len(), 1, "{:?}", c.carried);
        assert_eq!((c.carried[0].id.as_str(), c.carried[0].value.as_str()), ("f/0x1A", "Off"));
        assert_eq!(c.state.stores["S"].data, vec![0, 10, 0, 6, 5, 0, 0, 0]);
        let why: Vec<(&str, &str)> = c.left.iter().map(|l| (l.id.as_str(), l.why.as_str())).collect();
        assert_eq!(why, vec![("f/0xB", "70 is outside the range of BIOS 2"), ("f/0xC", "BIOS 2 has no such setting")]);
    }
}
