//! What the UI asks of the program, as one trait (the commands of the Tauri app up to 0.10). `real::Real` reads the BIOS
//! and the drives; `mock::Mock` (feature "mock") answers with this PC's values for the tests and the screenshots.

use serde::{Deserialize, Serialize};

use biostuner_core::catalog::{Available, Catalog};
use biostuner_core::cmo::Edit;
use biostuner_core::drives::Drive;
use biostuner_core::firmware::{CapsuleResult, Checked, Release};
use biostuner_core::live::Live;
use biostuner_core::snapshot::Manifest;
use biostuner_core::state::Values;
use biostuner_core::sys::System;

/// settings.json in BiosTunerData, in the form the Tauri app up to 0.10 wrote, so its settings carry over.
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Settings {
    /// x, y, width, height (physical pixels) and maximised.
    pub window: Option<(i32, i32, u32, u32, bool)>,
    pub changes_hidden: bool,
    /// The drive profiles and BIOS files are put on ("F:").
    pub drive: Option<String>,
    /// Where snapshots are kept (None: BiosTunerData/snapshots).
    pub snapshot_dir: Option<String>,
    /// { cards: ["bios", ..., "form:<page id>"], layouts: { "<columns>": { id: [row, col] } } }
    pub overview: Option<serde_json::Value>,
    /// The "how it works" strip on the overview is closed.
    pub guide_hidden: bool,
    /// Notices of the overview the user closed (their keys).
    pub notices_closed: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Info {
    pub system: System,
    pub bios_matches: bool,
    pub catalogue_bios: String,
    pub data_dir: String,
    pub nvram_error: Option<String>,
    pub catalogues: Vec<String>,
    /// "built in" or the imported catalogue file in use.
    pub catalogue_source: String,
    pub catalogue_template: bool,
    pub changes_hidden: bool,
    pub drive: Option<String>,
    pub snapshot_dir: String,
    /// The snapshots folder is one the user chose.
    pub snapshot_custom: bool,
    pub overview: Option<serde_json::Value>,
    pub guide_hidden: bool,
    pub notices_closed: Vec<String>,
    /// Stores a .CMO carries (settings outside them are shown only).
    pub profile_stores: Vec<String>,
}

/// What the values shown come from.
#[derive(Clone, Debug, Default)]
pub struct SeedInfo {
    /// "bios", "cmo" or "snapshot"
    pub kind: String,
    /// "BIOS 1805", "oc200co.CMO", "snapshot 2026-12-19_18-33-17"
    pub label: String,
    pub path: Option<String>,
    pub board: Option<String>,
    pub board_matches: bool,
    /// Shown settings of the profile's stores that differ from the BIOS now.
    pub differs_from_bios: usize,
    /// A snapshot of another BIOS version: what was carried over to this one.
    pub carry: Option<CarryReport>,
}

/// The settings of a snapshot of another BIOS version, carried over to the installed one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CarryReport {
    pub from_bios: String,
    pub to_bios: String,
    /// (setting, value)
    pub carried: Vec<(String, String)>,
    /// (setting, value, why it was not carried)
    pub left: Vec<(String, String, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct SeedValues {
    pub seed: SeedInfo,
    pub values: Values,
    /// ASUS text fields that can be changed (they have a number partner with the plain mapping).
    pub text_editable: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Written {
    pub path: String,
    /// Shown settings the profile changes against the BIOS now.
    pub differs_from_bios: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ProfileFile {
    pub name: String,
    pub path: String,
    /// "drive" or "saved" (BiosTunerData/profiles)
    pub place: String,
    pub size: u64,
    pub modified: u64,
    pub board: Option<String>,
    pub readable: bool,
    /// Shown settings of the profile's stores that differ from the BIOS now (0: the BIOS holds this profile).
    pub differs_from_bios: Option<usize>,
    /// A profile BiosTuner wrote: whether the changes it makes are in the BIOS.
    pub check: Option<ProfileCheck>,
}

/// The changes a profile BiosTuner wrote makes, compared with the BIOS now (profile_check.rs).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfileCheck {
    /// "loaded", "notloaded", "partly" or "otherbios"
    pub outcome: String,
    /// "all 12 changes in the BIOS", "not loaded yet", "10 of 12 changes in the BIOS"
    pub summary: String,
    /// When it was written (seconds since 1970) and for which BIOS.
    pub written: u64,
    pub bios: String,
    pub total: usize,
    /// The changes the BIOS does not hold: (setting, value of the profile, value of the BIOS).
    pub missing: Vec<(String, String, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct FwStatus {
    /// BIOS files on the chosen drive: (name, size).
    pub on_drive: Vec<(String, u64)>,
    pub drive: Option<String>,
    pub drive_error: Option<String>,
    pub last: Option<CapsuleResult>,
    pub bitlocker: String,
}

#[derive(Clone, Debug, Default)]
pub struct Imported {
    pub bios: String,
    pub items: usize,
    pub path: String,
    /// It is for the installed BIOS: BiosTuner uses it after a restart of the app.
    pub for_this_bios: bool,
}

/// What a file dialog is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// A .CMO to start from.
    Cmo,
    /// A folder for the snapshots.
    SnapshotFolder,
    /// A catalogue file to import.
    Catalogue,
}

pub type Diff = Vec<(String, Option<u64>, Option<u64>)>;

pub trait Api: Send + Sync {
    fn info(&self) -> Info;
    fn catalog(&self) -> Catalog;
    fn catalogues(&self) -> Vec<Available>;
    fn catalogue_import(&self, path: &str) -> Result<Imported, String>;
    /// Starts the program again (to use an imported catalogue).
    fn restart_app(&self);
    fn set_snapshot_dir(&self, path: Option<String>) -> Result<String, String>;
    fn set_overview(&self, v: serde_json::Value);
    fn set_guide_hidden(&self, hidden: bool);
    /// Remembers that a notice of the overview was closed.
    fn close_notice(&self, key: &str);
    fn set_changes_hidden(&self, hidden: bool);
    fn set_window(&self, place: (i32, i32, u32, u32, bool));
    fn save_settings(&self);
    /// The values of the starting point (read from the BIOS the first time).
    fn values(&self) -> Result<SeedValues, String>;
    fn seed_bios(&self) -> Result<SeedValues, String>;
    fn seed_cmo(&self, path: &str) -> Result<SeedValues, String>;
    fn seed_snapshot(&self, name: &str) -> Result<SeedValues, String>;
    fn write_cmo(&self, name: &str, edits: &[Edit], replace: bool) -> Result<Written, String>;
    fn profiles(&self) -> Result<Vec<ProfileFile>, String>;
    fn drives(&self) -> Vec<Drive>;
    fn set_drive(&self, drive: Option<String>);
    /// Calls `each` with every CPU sample (once a second), from a thread of its own.
    fn start_live(&self, each: Box<dyn Fn(Live) + Send>);
    fn snapshots(&self) -> Result<Vec<Manifest>, String>;
    fn snapshot_take(&self, reason: &str) -> Result<String, String>;
    fn snapshot_diff(&self, name: &str) -> Result<Diff, String>;
    fn snapshot_delete(&self, name: &str) -> Result<(), String>;
    fn fw_releases(&self) -> Result<Vec<Release>, String>;
    fn fw_download(&self, release: &Release, progress: &dyn Fn(u64, u64)) -> Result<Checked, String>;
    fn fw_put(&self, checked: &Checked) -> Result<String, String>;
    fn fw_status(&self) -> Result<FwStatus, String>;
    fn fw_remove(&self, name: &str) -> Result<(), String>;
    fn restart(&self, firmware: bool) -> Result<(), String>;
    fn open_folder(&self, name: &str) -> Result<(), String>;
    /// A file or folder chosen in Windows' dialog (None: cancelled).
    fn pick(&self, what: Pick, start: Option<String>) -> Option<String>;
    fn copy_text(&self, text: &str);
}
