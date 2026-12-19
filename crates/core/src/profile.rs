//! Profiles: named sets of setting values (the writable ones), kept as JSON in BiosTunerData/profiles and keyed by
//! store and field name ("AodSetupRpl/AodNbioSocketPPTLimit"), so a profile still loads after a BIOS update whose
//! catalogue numbers its questions differently. Loading a profile gives the changes that make the current
//! settings match it; they are written like any other change.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::apply::Change;
use crate::catalog::{Catalog, Item, Route};
use crate::state::State;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub created: u64,
    /// The BIOS version it was saved on.
    pub bios: String,
    #[serde(default)]
    pub note: String,
    /// "Store/Field" -> value.
    pub values: BTreeMap<String, u64>,
}

pub fn key(it: &Item) -> Option<String> {
    Some(format!("{}/{}", it.store.as_deref()?, it.field.as_deref()?))
}

fn file_name(name: &str) -> Result<String> {
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || " -_.()".contains(c) { c } else { '_' }).collect();
    let clean = clean.trim().trim_matches('.').to_string();
    if clean.is_empty() {
        bail!("a profile needs a name");
    }
    Ok(format!("{clean}.json"))
}

/// The writable settings of `state` (with `changes` on top), as a profile.
pub fn capture(cat: &Catalog, state: &State, changes: &[Change], name: &str, note: &str) -> Profile {
    let mut values = BTreeMap::new();
    for it in cat.items.iter().filter(|i| i.route != Route::Readonly) {
        if let (Some(v), Some(k)) = (state.value(it), key(it)) {
            values.entry(k).or_insert(v);
        }
    }
    for c in changes {
        if let Some(k) = cat.item(&c.id).and_then(key) {
            values.insert(k, c.value);
        }
    }
    let created = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    Profile { name: name.trim().into(), created, bios: cat.bios.clone(), note: note.into(), values }
}

pub fn save(dir: &Path, p: &Profile) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    std::fs::write(dir.join(file_name(&p.name)?), serde_json::to_vec_pretty(p)?).context("save profile")
}

pub fn list(dir: &Path) -> Vec<Profile> {
    let mut v: Vec<Profile> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .collect();
    v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    v
}

pub fn delete(dir: &Path, name: &str) -> Result<()> {
    std::fs::remove_file(dir.join(file_name(name)?)).context("delete profile")
}

/// The changes that make the current settings match the profile, and how many of its values this catalogue has no
/// writable setting for.
pub fn changes(cat: &Catalog, state: &State, p: &Profile) -> (Vec<Change>, usize) {
    let mut by_key: BTreeMap<String, &Item> = BTreeMap::new();
    for it in cat.items.iter().filter(|i| i.route != Route::Readonly) {
        if let Some(k) = key(it) {
            by_key.entry(k).or_insert(it);
        }
    }
    let mut out = Vec::new();
    let mut missing = 0;
    for (k, v) in &p.values {
        match by_key.get(k) {
            Some(it) => {
                if state.value(it).is_some_and(|now| now != *v) && it.accepts(*v) {
                    out.push(Change { id: it.id.clone(), value: *v });
                }
            }
            None => missing += 1,
        }
    }
    (out, missing)
}
