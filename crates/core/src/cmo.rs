//! ASUS .CMO profiles (the BIOS's "Save to USB"): EFI-compressed text holding the C typedefs and, per settings
//! store, a `$ProfileData(STRUCT)` hex dump of its bytes. Loading one gives the changes that make the settings
//! Windows can write match it, translates its Ai Tweaker Curve Optimizer and Curve Shaper values into AMD
//! Overclocking (whose active values override Ai Tweaker's), and lists what differs in the locked stores.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::apply::Change;
use crate::catalog::{Catalog, Route};
use crate::cond::item_visibility;
use crate::state::{State, StoreData, get};

pub struct Cmo {
    /// The board the profile was saved on ("ROG-STRIX-X870-I-GAMING-WIFI").
    pub board: String,
    /// Struct name -> the store's bytes.
    pub structs: BTreeMap<String, Vec<u8>>,
}

pub fn parse(file: &[u8]) -> Result<Cmo> {
    let raw = crate::efi_decompress::decompress(file).context("not an ASUS .CMO profile")?;
    let text = String::from_utf8_lossy(&raw);
    if !text.starts_with("$ProfileData") {
        bail!("not an ASUS .CMO profile");
    }
    let board: String = raw.get(15..80).unwrap_or(&[]).iter().take_while(|c| **c != 0).map(|c| *c as char).collect();
    let mut structs = BTreeMap::new();
    let mut rest = &text[..];
    while let Some(i) = rest.find("$ProfileData(") {
        rest = &rest[i + 13..];
        let Some(close) = rest.find(')') else { break };
        let name = rest[..close].to_string();
        let body_end = rest.find("$End").unwrap_or(rest.len());
        let hex: String = rest[close + 1..body_end].chars().filter(|c| c.is_ascii_hexdigit()).collect();
        let bytes = (0..hex.len() / 2).map(|k| u8::from_str_radix(&hex[2 * k..2 * k + 2], 16)).collect::<Result<Vec<_>, _>>()?;
        structs.insert(name, bytes);
        rest = &rest[body_end..];
    }
    if structs.is_empty() {
        bail!("the .CMO holds no settings");
    }
    Ok(Cmo { board, structs })
}

impl Cmo {
    /// The profile's stores as a State, named as the catalogue names them.
    pub fn state(&self, cat: &Catalog) -> State {
        let mut s = State::default();
        for st in &cat.stores {
            if let Some(b) = st.struct_name.as_ref().and_then(|n| self.structs.get(n)) {
                s.stores.insert(st.name.clone(), StoreData { name: st.name.clone(), guid: st.guid.clone(), attr: 7, size: b.len(), data: b.clone() });
            }
        }
        s
    }
}

/// Setup fields that hold the profile's own bookkeeping (its name, slot, the last loaded profile): never changes.
fn bookkeeping(field: &str) -> bool {
    ["SaveSetupProfile", "LoadSetupProfile", "LastSetupProfileName", "SaveSetupProfileToUsb", "LoadSetupProfileFromUsb"].iter().any(|p| field.starts_with(p))
}

#[derive(Clone, Debug, Serialize)]
pub struct Plan {
    /// Writable settings that differ (one per store field).
    pub changes: Vec<Change>,
    /// Of those, the ids that come from Ai Tweaker values translated into AMD Overclocking.
    pub translated: Vec<String>,
    /// Settings in locked stores that differ and are shown in the BIOS: (id, now, profile).
    pub locked: Vec<(String, Option<u64>, Option<u64>)>,
}

pub fn plan(cat: &Catalog, now: &State, target: &State) -> Plan {
    let idx = cat.index();
    let mut changes: Vec<Change> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let push = |changes: &mut Vec<Change>, id: &str, v: u64| {
        if let Some(c) = changes.iter_mut().find(|c| c.id == id) {
            c.value = v;
        } else {
            changes.push(Change { id: id.into(), value: v });
        }
    };
    for it in cat.items.iter().filter(|i| i.route != Route::Readonly) {
        if it.field.as_deref().is_some_and(bookkeeping) {
            continue;
        }
        let (Some(a), Some(b)) = (now.value(it), target.value(it)) else { continue };
        if !seen.insert((it.store.clone(), it.offset)) {
            continue;
        }
        if a != b && it.accepts(b) {
            push(&mut changes, &it.id, b);
        }
    }
    // Ai Tweaker -> AMD Overclocking, by field name, for the groups where an active AMD Overclocking value replaces
    // Ai Tweaker's: the Curve Optimizer (when the profile's Ai Tweaker mode is not Auto), the GFX Curve Optimizer,
    // and each Curve Shaper point that is not Auto.
    let mut translated = Vec::new();
    let ai = target.stores.get("VARSTORE_OCMR_SETTINGS_NAME");
    let field_of = |store: &str, f: &str| cat.items.iter().find(|i| i.store.as_deref() == Some(store) && i.field.as_deref() == Some(f) && i.route != Route::Readonly);
    let ai_struct = fields_of(cat, "VARSTORE_OCMR_SETTINGS_NAME");
    if let (Some(ai), Some(ai_struct)) = (ai, ai_struct) {
        let ai_val = |f: &str| ai_struct.get(f).and_then(|(o, s)| get(&ai.data, *o, *s));
        let mut groups: Vec<Vec<String>> = Vec::new();
        if ai_val("AodCurveOptimizer").is_some_and(|v| v != 0) {
            let mut g = vec!["AodCurveOptimizer".to_string(), "AodAllCoreCurveOptimizerSign".into(), "AodAllCoreCurveOptimizerMagnitude".into()];
            for k in 0..64 {
                g.push(format!("AodPerCoreCurveOptimizerSign[{k}]"));
                g.push(format!("AodPerCoreCurveOptimizerMagnitude[{k}]"));
            }
            groups.push(g);
        }
        if ai_val("AodGfxCurveOptimizer").is_some_and(|v| v != 0) {
            groups.push(vec!["AodGfxCurveOptimizer".into(), "AodGfxCurveOptimizerSign".into(), "AodGfxCurveOptimizerMagnitude".into()]);
        }
        for f in ["Min", "Low", "Med", "High", "Max"] {
            for t in ["Low", "Med", "High"] {
                let base = format!("AodCurveShaper{f}Frq{t}Temp");
                if ai_val(&base).is_some_and(|v| v != 255) {
                    groups.push(vec![base.clone(), format!("{base}Sign"), format!("{base}Magnitude")]);
                }
            }
        }
        for f in groups.into_iter().flatten() {
            let (Some(v), Some(it)) = (ai_val(&f), field_of("AodSetupRpl", &f)) else { continue };
            if !it.accepts(v) || now.value(it) == Some(v) && !changes.iter().any(|c| c.id == it.id) {
                continue;
            }
            push(&mut changes, &it.id, v);
            translated.push(it.id.clone());
        }
    }
    let get_now = |id: &str| idx.get(id).and_then(|i| now.value(i));
    let mut locked = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for it in cat.items.iter().filter(|i| i.route == Route::Readonly) {
        let (a, b) = (now.value(it), target.value(it));
        if a.is_some() && b.is_some() && a != b && !item_visibility(it, &get_now).hidden && seen.insert((it.store.clone(), it.offset)) {
            locked.push((it.id.clone(), a, b));
        }
    }
    Plan { changes, translated, locked }
}

/// Field name -> (offset, size) of a store, from its items' field names.
fn fields_of(cat: &Catalog, store: &str) -> Option<BTreeMap<String, (u32, u32)>> {
    let m: BTreeMap<String, (u32, u32)> = cat
        .items
        .iter()
        .filter(|i| i.store.as_deref() == Some(store))
        .filter_map(|i| Some((i.field.clone()?, (i.offset?, i.size))))
        .collect();
    (!m.is_empty()).then_some(m)
}
