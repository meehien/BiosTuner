//! Snapshots: every settings store the catalogue uses, as the .bin files dump-bios-vars.ps1 makes, with a manifest.
//! Taken before every write; a snapshot can be compared with the current settings and turned into changes.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::catalog::Catalog;
use crate::nvram::FileNvram;
use crate::state::State;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub name: String,
    /// Seconds since 1970 (UTC).
    pub time: u64,
    pub bios: String,
    pub reason: String,
    pub stores: Vec<String>,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Saves `state` under `dir/<UTC time>` and returns its name.
pub fn take(cat: &Catalog, state: &State, dir: &Path, reason: &str) -> Result<String> {
    let t = now();
    let mut name = utc_name(t);
    let mut k = 1;
    while dir.join(&name).exists() {
        k += 1;
        name = format!("{}-{k}", utc_name(t));
    }
    let d = dir.join(&name);
    std::fs::create_dir_all(&d).with_context(|| format!("create {}", d.display()))?;
    for s in state.stores.values() {
        std::fs::write(d.join(format!("{}.bin", s.name)), &s.data).with_context(|| format!("write snapshot of {}", s.name))?;
    }
    let m = Manifest { name: name.clone(), time: t, bios: cat.bios.clone(), reason: reason.into(), stores: state.stores.keys().cloned().collect() };
    std::fs::write(d.join("manifest.json"), serde_json::to_vec_pretty(&m)?)?;
    Ok(name)
}

pub fn list(dir: &Path) -> Vec<Manifest> {
    let mut v: Vec<Manifest> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path().join("manifest.json")).ok()?).ok())
        .collect();
    v.sort_by(|a, b| b.time.cmp(&a.time).then(b.name.cmp(&a.name)));
    v
}

/// The stores of a snapshot, read like NVRAM.
pub fn load(cat: &Catalog, dir: &Path, name: &str) -> Result<State> {
    let d: PathBuf = dir.join(name);
    if !d.join("manifest.json").exists() {
        anyhow::bail!("no snapshot {name}");
    }
    Ok(State::read(cat, &FileNvram(d)))
}

pub fn delete(dir: &Path, name: &str) -> Result<()> {
    let d = dir.join(name);
    if !d.join("manifest.json").exists() || name.contains(['/', '\\']) || name.starts_with('.') {
        anyhow::bail!("no snapshot {name}");
    }
    std::fs::remove_dir_all(&d).with_context(|| format!("delete {}", d.display()))
}

/// 2026-12-19_14-05-36 (UTC), from seconds since 1970.
pub fn utc_name(t: u64) -> String {
    let (d, s) = ((t / 86400) as i64, t % 86400);
    // Civil date from days (Howard Hinnant's algorithm).
    let z = d + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + (month <= 2) as i64;
    format!("{year:04}-{month:02}-{day:02}_{:02}-{:02}-{:02}", s / 3600, s % 3600 / 60, s % 60)
}

#[cfg(test)]
mod tests {
    #[test]
    fn names() {
        assert_eq!(super::utc_name(0), "1970-01-01_00-00-00");
        assert_eq!(super::utc_name(1_797_689_136), "2026-12-19_14-05-36");
    }
}
