//! BiosTuner is portable: settings, snapshots, profiles, logs and the WebView2 profile of its window are in
//! `BiosTunerData` next to the program, nothing goes to %APPDATA% or %LOCALAPPDATA%. Copying the folder moves the
//! app with everything it keeps.

use std::path::PathBuf;

use anyhow::{Context, Result};

pub const DATA_DIR: &str = "BiosTunerData";

/// `BiosTunerData` beside the executable (BIOSTUNER_DATA overrides it, for tests). Created if missing; an error
/// when it cannot be written, so the caller can say so instead of writing somewhere else.
pub fn data_dir() -> Result<PathBuf> {
    let dir = match std::env::var_os("BIOSTUNER_DATA") {
        Some(d) => PathBuf::from(d),
        None => exe_dir()?.join(DATA_DIR),
    };
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let probe = dir.join(".write-test");
    std::fs::write(&probe, b"").with_context(|| format!("cannot write to {}", dir.display()))?;
    let _ = std::fs::remove_file(probe);
    Ok(dir)
}

pub fn exe_dir() -> Result<PathBuf> {
    Ok(std::env::current_exe().context("own path")?.parent().context("own folder")?.to_path_buf())
}

pub fn sub(name: &str) -> Result<PathBuf> {
    let d = data_dir()?.join(name);
    std::fs::create_dir_all(&d).with_context(|| format!("cannot create {}", d.display()))?;
    Ok(d)
}

/// The folder snapshots are kept in: the one chosen in the app's settings (settings.json, "snapshot_dir"), else
/// BiosTunerData/snapshots.
pub fn snapshots_dir() -> Result<PathBuf> {
    let chosen = std::fs::read(data_dir()?.join("settings.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v.get("snapshot_dir")?.as_str().map(PathBuf::from));
    match chosen {
        Some(d) => {
            std::fs::create_dir_all(&d).with_context(|| format!("cannot create {}", d.display()))?;
            Ok(d)
        }
        None => sub("snapshots"),
    }
}
