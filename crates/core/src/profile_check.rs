//! Whether a profile BiosTuner wrote is in the BIOS. When a .CMO is written, the settings it changes against the
//! BIOS of that moment are kept next to the copy in BiosTunerData/profiles (<name>.json: setting, old value, new
//! value). After the profile was loaded in the BIOS and Windows started again, each of them is compared with the
//! BIOS: the new value, the old one (the profile was not loaded yet) or another one.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::catalog::{Catalog, Item};
use crate::cmo::{differences, label};
use crate::state::State;

/// One setting a profile changes, with both values as the BIOS screen shows them.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Change {
    pub id: String,
    pub prompt: String,
    pub from: String,
    pub to: String,
}

/// What BiosTuner keeps of a profile it wrote.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub name: String,
    /// Seconds since 1970 (UTC).
    pub written: u64,
    pub bios: String,
    /// SHA-256 of the .CMO, so that a copy (the one on the drive) is known as the same profile.
    pub sha256: String,
    pub changes: Vec<Change>,
}

/// The record of a profile written from `state` while the BIOS held `now`.
pub fn record(cat: &Catalog, name: &str, cmo: &[u8], now: &State, state: &State, written: u64) -> Record {
    let changes = differences(cat, now, state)
        .into_iter()
        .map(|d| Change { prompt: cat.item(&d.id).map(|i| i.prompt.trim().to_string()).unwrap_or_default(), id: d.id, from: d.from, to: d.to })
        .collect();
    Record { name: name.into(), written, bios: cat.bios.clone(), sha256: crate::firmware::sha256_hex(cmo), changes }
}

pub fn file(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.json"))
}

pub fn save(dir: &Path, r: &Record) -> Result<()> {
    let p = file(dir, &r.name);
    std::fs::write(&p, serde_json::to_vec_pretty(r)?).with_context(|| format!("write {}", p.display()))
}

pub fn load(dir: &Path, name: &str) -> Option<Record> {
    serde_json::from_slice(&std::fs::read(file(dir, name)).ok()?).ok()
}

/// Every record in `dir`, newest first.
pub fn all(dir: &Path) -> Vec<Record> {
    let mut v: Vec<Record> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .collect();
    v.sort_by(|a, b| b.written.cmp(&a.written));
    v
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// Every change is in the BIOS.
    Loaded,
    /// No change is: the BIOS holds the old values.
    NotLoaded,
    /// Some changes are in the BIOS, the others hold the old or another value.
    Partly,
    /// The profile was written for another BIOS version.
    OtherBios,
}

/// One change and what the BIOS holds now.
#[derive(Clone, Debug, Serialize)]
pub struct Now {
    pub change: Change,
    pub now: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Check {
    pub outcome: Outcome,
    pub total: usize,
    pub in_bios: usize,
    /// The changes the BIOS does not hold, with its value.
    pub not_in_bios: Vec<Now>,
}

impl Check {
    /// One line for the user: "all 12 changes are in the BIOS".
    pub fn summary(&self, bios: &str) -> String {
        match self.outcome {
            Outcome::Loaded if self.total == 0 => "it changes nothing against the BIOS".into(),
            Outcome::Loaded => format!("all {} in the BIOS", plural(self.total)),
            Outcome::NotLoaded => "not loaded yet".into(),
            Outcome::Partly => format!("{} of {} in the BIOS", self.in_bios, plural(self.total)),
            Outcome::OtherBios => format!("written for BIOS {bios}"),
        }
    }
}

fn plural(n: usize) -> String {
    if n == 1 { "1 change".into() } else { format!("{n} changes") }
}

fn shown(it: &Item, s: &State) -> Option<String> {
    if it.kind == "string" { s.text(it) } else { s.value(it).map(|v| label(it, v)) }
}

/// The record compared with the BIOS as it is now (`now`, read with `cat`).
pub fn check(cat: &Catalog, r: &Record, now: &State) -> Check {
    if r.bios != cat.bios {
        return Check { outcome: Outcome::OtherBios, total: r.changes.len(), in_bios: 0, not_in_bios: vec![] };
    }
    let mut in_bios = 0;
    let mut still_old = 0;
    let mut not_in_bios = Vec::new();
    for c in &r.changes {
        let v = cat.item(&c.id).and_then(|i| shown(i, now)).unwrap_or_else(|| "-".into());
        if v == c.to {
            in_bios += 1;
        } else {
            if v == c.from {
                still_old += 1;
            }
            not_in_bios.push(Now { change: c.clone(), now: v });
        }
    }
    let total = r.changes.len();
    let outcome = if in_bios == total {
        Outcome::Loaded
    } else if in_bios == 0 && still_old == total {
        Outcome::NotLoaded
    } else {
        Outcome::Partly
    };
    Check { outcome, total, in_bios, not_in_bios }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::StoreData;

    fn state(bytes: [u8; 4]) -> State {
        let mut s = State::default();
        s.stores.insert("S".into(), StoreData { name: "S".into(), guid: "g".into(), attr: 7, data: bytes.to_vec(), size: 4 });
        s
    }

    /// The record keeps what the profile changes; the check tells loaded, not loaded and partly apart.
    #[test]
    fn record_and_check() {
        let cat = Catalog::parse(
            &serde_json::json!({
                "bios": "1805", "board": "B",
                "stores": [{"name": "S", "guid": "g", "size": 4, "route": "readonly", "struct": "X"}],
                "forms": [{"id": "f/1", "title": "Page"}],
                "items": [
                    {"id": "f/0xA", "form": "f/1", "kind": "oneof", "prompt": "Mode", "store": "S", "offset": 0, "size": 1, "options": [[0, "Auto"], [1, "On"]], "default": 0, "route": "readonly"},
                    {"id": "f/0xB", "form": "f/1", "kind": "numeric", "prompt": "Level", "store": "S", "offset": 1, "size": 1, "default": 10, "min": 0, "max": 100, "step": 1, "route": "readonly"}
                ],
            })
            .to_string(),
        )
        .unwrap();
        let (before, profile) = (state([0, 10, 0, 0]), state([1, 50, 0, 0]));
        let r = record(&cat, "oc", b"cmo", &before, &profile, 5);
        assert_eq!(r.changes.iter().map(|c| (c.prompt.as_str(), c.from.as_str(), c.to.as_str())).collect::<Vec<_>>(), vec![("Mode", "Auto", "On"), ("Level", "10", "50")]);
        assert_eq!(check(&cat, &r, &before).outcome, Outcome::NotLoaded);
        assert_eq!(check(&cat, &r, &profile).outcome, Outcome::Loaded);
        let c = check(&cat, &r, &state([1, 20, 0, 0]));
        assert_eq!((c.outcome, c.in_bios, c.not_in_bios[0].now.as_str()), (Outcome::Partly, 1, "20"));
        assert_eq!(c.summary("1805"), "1 of 2 changes in the BIOS");
        let other = Record { bios: "1817".into(), ..r };
        assert_eq!(check(&cat, &other, &profile).outcome, Outcome::OtherBios);
    }
}
