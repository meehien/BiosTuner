//! Profiles: named sets of setting values (the writable ones), kept as JSON in BiosTunerData/profiles. Loading a
//! profile gives the changes that make the current settings match it; they are written like any other change.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::apply::Change;
use crate::catalog::{Catalog, Route};
use crate::state::State;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub created: u64,
    pub bios: String,
    #[serde(default)]
    pub note: String,
    /// Item id -> value; one item per store field.
    pub values: BTreeMap<String, u64>,
}

fn file_name(name: &str) -> Result<String> {
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || " -_.()".contains(c) { c } else { '_' }).collect();
    let clean = clean.trim().trim_matches('.').to_string();
    if clean.is_empty() {
        bail!("a profile needs a name");
    }
    Ok(format!("{clean}.json"))
}

/// The writable settings of `state`, one item per store field, as a profile.
pub fn capture(cat: &Catalog, state: &State, name: &str, note: &str) -> Profile {
    let mut seen = std::collections::HashSet::new();
    let mut values = BTreeMap::new();
    for it in cat.items.iter().filter(|i| i.route != Route::Readonly) {
        if let (Some(v), Some(s), Some(o)) = (state.value(it), it.store.clone(), it.offset) {
            if seen.insert((s, o)) {
                values.insert(it.id.clone(), v);
            }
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

/// The changes that make the current settings match the profile (items the catalogue no longer has are left out).
pub fn changes(cat: &Catalog, state: &State, p: &Profile) -> Vec<Change> {
    p.values
        .iter()
        .filter_map(|(id, v)| {
            let it = cat.item(id)?;
            (it.route != Route::Readonly && state.value(it)? != *v).then(|| Change { id: id.clone(), value: *v })
        })
        .collect()
}
