//! Stand-in backend for the tests and screenshots (build/ui-mock.js of the Tauri UI up to 0.10, in Rust): the real catalogue of BIOS
//! 1805, this PC's values (build/mock-values.json, made with `BiosTuner-cli values --nvram <snapshot>`), CPU readings
//! like this 9950X3D at the desktop, two profiles, two snapshots and ASUS's list of three versions.

use std::sync::Mutex;

use biostuner_core::catalog::{Available, Catalog};
use biostuner_core::cmo::Edit;
use biostuner_core::drives::Drive;
use biostuner_core::firmware::{Checked, Release};
use biostuner_core::live::Live;
use biostuner_core::snapshot::Manifest;
use biostuner_core::state::Values;
use biostuner_core::sys::System;

use crate::api::*;

const CATALOG: &str = include_str!("../../../catalog/1805/catalog.json");
const VALUES: &str = include_str!("../../../build/mock-values.json");

/// ASUS text fields with a number partner in this PC's values (Ai Tweaker DRAM timings).
const TEXT_EDITABLE: &[&str] = &[
    "setup/0x302E", "setup/0x300E", "setup/0x3011", "setup/0x300F", "setup/0x3010", "setup/0x3012", "setup/0x3013", "setup/0x3014",
    "setup/0x3015", "setup/0x3016", "setup/0x3017", "setup/0x3018", "setup/0x3019", "setup/0x301A", "setup/0x301B", "setup/0x301C",
    "setup/0x301D", "setup/0x301E", "setup/0x301F", "setup/0x3020", "setup/0x3021", "setup/0x3022", "setup/0x3023", "setup/0x3024",
    "setup/0x3025", "setup/0x3026", "setup/0x3027", "setup/0x3028", "setup/0x3029", "setup/0x302A", "setup/0x302B", "setup/0x302C",
    "setup/0x302F", "setup/0x3030", "setup/0x3031", "setup/0x3032",
];

/// What the mock was asked to do, for the tests to check.
#[derive(Default, Debug, Clone)]
pub struct Calls {
    pub written: Option<(String, Vec<Edit>, bool)>,
    pub overview: Option<serde_json::Value>,
    pub guide_hidden: Option<bool>,
    pub changes_hidden: Option<bool>,
    pub drive: Option<Option<String>>,
    pub snapshot_dir: Option<Option<String>>,
    pub imported: Option<String>,
    pub copied: Vec<String>,
    pub opened: Vec<String>,
    pub restarted: Option<bool>,
}

pub struct Mock {
    pub cat: Catalog,
    values: Values,
    seed: Mutex<SeedInfo>,
    profiles: Mutex<Vec<ProfileFile>>,
    on_drive: Mutex<Vec<(String, u64)>>,
    drive: Mutex<Option<String>>,
    snap_dir: Mutex<Option<String>>,
    pub overview: Option<serde_json::Value>,
    pub changes_hidden: bool,
    pub calls: Mutex<Calls>,
    notices_closed: Mutex<Vec<String>>,
}

fn seed_of(kind: &str, label: &str, path: Option<&str>, differs: usize) -> SeedInfo {
    SeedInfo {
        kind: kind.into(),
        label: label.into(),
        path: path.map(String::from),
        board: (kind == "cmo").then(|| "ROG-STRIX-X870-I-GAMING-WIFI".into()),
        board_matches: true,
        differs_from_bios: differs,
        carry: None,
    }
}

/// The snapshot the mock took on BIOS 1681 before the update to the installed 1805.
pub const OLD_SNAPSHOT: &str = "2026-12-18_13-21-02";

impl Default for Mock {
    fn default() -> Self {
        Mock::new()
    }
}

impl Mock {
    pub fn new() -> Mock {
        let cat = Catalog::parse(CATALOG).expect("catalogue");
        let v: serde_json::Value = serde_json::from_str(VALUES).expect("values");
        let mut values = Values::default();
        for (k, x) in v["numbers"].as_object().into_iter().flatten() {
            if let Some(n) = x.as_u64() {
                values.numbers.insert(k.clone(), n);
            }
        }
        for (k, x) in v["texts"].as_object().into_iter().flatten() {
            if let Some(t) = x.as_str() {
                values.texts.insert(k.clone(), t.into());
            }
        }
        let p = |name: &str, size, modified, differs| ProfileFile {
            name: name.into(),
            path: format!("F:\\{name}.CMO"),
            place: "drive".into(),
            size,
            modified,
            board: Some("ROG-STRIX-X870-I-GAMING-WIFI".into()),
            readable: true,
            differs_from_bios: Some(differs),
            check: None,
        };
        let mut oc = p("oc200co", 23434, 1796457420, 0);
        let m = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        oc.check = Some(ProfileCheck {
            outcome: "partly".into(),
            summary: "10 of 12 changes in the BIOS".into(),
            written: 1796457400,
            bios: "1805".into(),
            total: 12,
            missing: vec![m("Memory Context Restore", "Enabled", "Disabled"), m("Max CPU Boost Clock Override(+)", "200", "0")],
        });
        Mock {
            cat,
            values,
            seed: Mutex::new(seed_of("bios", "BIOS 1805", None, 0)),
            profiles: Mutex::new(vec![oc, p("default", 23356, 1794994320, 214)]),
            on_drive: Mutex::new(vec![("ROG-STRIX-X870-I-GAMING-WIFI-ASUS-1805.CAP".into(), 33558528)]),
            drive: Mutex::new(Some("F:".into())),
            snap_dir: Mutex::new(None),
            overview: None,
            changes_hidden: false,
            calls: Mutex::new(Calls::default()),
            notices_closed: Mutex::new(vec![]),
        }
    }

    pub fn without_drive(self) -> Mock {
        *self.drive.lock().unwrap() = None;
        self
    }

    fn seed_values(&self) -> SeedValues {
        SeedValues { seed: self.seed.lock().unwrap().clone(), values: self.values.clone(), text_editable: TEXT_EDITABLE.iter().map(|s| s.to_string()).collect() }
    }

    /// One CPU sample as Windows' counters give it at the desktop.
    pub fn live() -> Live {
        let w = [1.3, 0.2, 0.1, 0.1, 0.1, 0.1, 0.3, 0.1, 0.9, 3.1, 0.5, 2.0, 4.4, 5.2, 1.5, 0.3];
        let mhz = [5303., 3597., 3282., 3671., 3901., 4309., 5466., 2960., 4667., 5417., 4456., 4979., 5661., 5585., 5074., 4578.];
        Live {
            note: String::new(),
            package_w: Some(47.3),
            core_w: w.iter().map(|x| Some(*x)).collect(),
            core_mhz: mhz.iter().map(|x| Some(*x)).collect(),
            utility_pct: Some(4.8),
            perf_limit_pct: Some(100.0),
            samples: 12,
        }
    }

    pub fn snaps() -> Vec<Manifest> {
        let m = |name: &str, time, reason: &str| Manifest { name: name.into(), time, bios: "1805".into(), reason: reason.into(), stores: vec!["x".into(); 31] };
        let mut old = m(OLD_SNAPSHOT, 1797600062, "before the BIOS update to 1805");
        old.bios = "1681".into();
        vec![m("2026-12-19_14-05-36", 1797689136, "before the BIOS update to 1817"), m("2026-12-19_13-12-27", 1797685947, "taken by hand"), old]
    }
}

impl Api for Mock {
    fn info(&self) -> Info {
        let drive = self.drive.lock().unwrap().clone();
        let sd = self.snap_dir.lock().unwrap().clone();
        Info {
            system: System {
                bios: "1805".into(),
                bios_date: "09/18/2026".into(),
                board: "ROG STRIX X870-I GAMING WIFI".into(),
                vendor: "ASUSTeK COMPUTER INC.".into(),
                cpu: "AMD Ryzen 9 9950X3D 16-Core Processor".into(),
                admin: true,
            },
            bios_matches: true,
            catalogue_bios: "1805".into(),
            data_dir: "D:\\Tools\\BiosTuner\\BiosTunerData".into(),
            nvram_error: None,
            catalogues: vec!["1805".into(), "1817".into()],
            catalogue_source: "built in".into(),
            catalogue_template: true,
            changes_hidden: self.changes_hidden,
            drive,
            snapshot_custom: sd.is_some(),
            snapshot_dir: sd.unwrap_or_else(|| "D:\\Tools\\BiosTuner\\BiosTunerData\\snapshots".into()),
            overview: self.overview.clone(),
            guide_hidden: false,
            notices_closed: self.notices_closed.lock().unwrap().clone(),
            profile_stores: ["AMD_PBS_SETUP", "AMITSESetup", "AmdSetupRPL", "AodSetupRpl", "AsusHwmSetupOneof", "AsusQFanSetupData", "NetworkStackVar", "Setup", "SetupLedData", "UsbSupport", "VARSTORE_OCMR_SETTINGS_NAME"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        }
    }

    fn catalog(&self) -> Catalog {
        self.cat.clone()
    }

    fn catalogues(&self) -> Vec<Available> {
        ["1805", "1817"]
            .iter()
            .map(|b| Available { bios: b.to_string(), board: "ROG STRIX X870-I GAMING WIFI".into(), source: "built in".into(), items: 2928, template: true })
            .collect()
    }

    fn catalogue_import(&self, path: &str) -> Result<Imported, String> {
        self.calls.lock().unwrap().imported = Some(path.into());
        Ok(Imported {
            bios: "1805".into(),
            items: 2928,
            path: "D:\\Tools\\BiosTuner\\BiosTunerData\\catalogues\\rog-strix-x870-i-gaming-wifi-bios-1805-settings-catalogue.json".into(),
            for_this_bios: true,
        })
    }

    fn restart_app(&self) {}

    fn set_snapshot_dir(&self, path: Option<String>) -> Result<String, String> {
        self.calls.lock().unwrap().snapshot_dir = Some(path.clone());
        *self.snap_dir.lock().unwrap() = path.clone();
        Ok(path.unwrap_or_else(|| "D:\\Tools\\BiosTuner\\BiosTunerData\\snapshots".into()))
    }

    fn set_overview(&self, v: serde_json::Value) {
        self.calls.lock().unwrap().overview = Some(v);
    }

    fn close_notice(&self, key: &str) {
        self.notices_closed.lock().unwrap().push(key.into());
    }

    fn set_guide_hidden(&self, hidden: bool) {
        self.calls.lock().unwrap().guide_hidden = Some(hidden);
    }

    fn set_changes_hidden(&self, hidden: bool) {
        self.calls.lock().unwrap().changes_hidden = Some(hidden);
    }

    fn set_window(&self, _place: (i32, i32, u32, u32, bool)) {}

    fn save_settings(&self) {}

    fn values(&self) -> Result<SeedValues, String> {
        Ok(self.seed_values())
    }

    fn seed_bios(&self) -> Result<SeedValues, String> {
        *self.seed.lock().unwrap() = seed_of("bios", "BIOS 1805", None, 0);
        Ok(self.seed_values())
    }

    fn seed_cmo(&self, path: &str) -> Result<SeedValues, String> {
        let label = path.rsplit('\\').next().unwrap_or(path);
        *self.seed.lock().unwrap() = seed_of("cmo", label, Some(path), 3);
        Ok(self.seed_values())
    }

    fn seed_snapshot(&self, name: &str) -> Result<SeedValues, String> {
        let mut s = seed_of("snapshot", &format!("snapshot {name}"), None, 2);
        if name == OLD_SNAPSHOT {
            s.label = format!("snapshot {name} (BIOS 1681)");
            s.differs_from_bios = 5;
            let c = |a: &str, b: &str| (a.to_string(), b.to_string());
            s.carry = Some(CarryReport {
                from_bios: "1681".into(),
                to_bios: "1805".into(),
                carried: vec![c("PBO Limits", "Manual"), c("PPT Limit", "200000"), c("TDC Limit", "160000"), c("EDC Limit", "225000"), c("Curve Optimizer", "All Cores")],
                left: vec![("Memory Training Mode".into(), "Fast".into(), "BIOS 1805 has no such setting".into())],
            });
        }
        *self.seed.lock().unwrap() = s;
        Ok(self.seed_values())
    }

    fn write_cmo(&self, name: &str, edits: &[Edit], replace: bool) -> Result<Written, String> {
        self.calls.lock().unwrap().written = Some((name.into(), edits.to_vec(), replace));
        let drive = self.drive.lock().unwrap().clone().unwrap_or_default();
        let path = format!("{drive}\\{name}.CMO");
        let mut ps = self.profiles.lock().unwrap();
        if !ps.iter().any(|p| p.path == path) {
            ps.insert(0, ProfileFile { name: name.into(), path: path.clone(), place: "drive".into(), size: 23434, modified: 1797700100, board: Some("ROG-STRIX-X870-I-GAMING-WIFI".into()), readable: true, differs_from_bios: None, check: Some(ProfileCheck { outcome: "notloaded".into(), summary: "not loaded yet".into(), written: 1797700100, bios: "1805".into(), total: edits.len(), missing: vec![] }) });
        }
        Ok(Written { path, differs_from_bios: edits.len() })
    }

    fn profiles(&self) -> Result<Vec<ProfileFile>, String> {
        let has_drive = self.drive.lock().unwrap().is_some();
        Ok(self.profiles.lock().unwrap().iter().filter(|p| has_drive || p.place != "drive").cloned().collect())
    }

    fn drives(&self) -> Vec<Drive> {
        vec![
            Drive { letter: "C:".into(), label: "Windows".into(), fs: "NTFS".into(), kind: "fixed".into(), size: 1_999_000_000_000, free: 800_000_000_000 },
            Drive { letter: "F:".into(), label: String::new(), fs: "FAT32".into(), kind: "removable".into(), size: 15_986_589_696, free: 15_952_863_232 },
        ]
    }

    fn set_drive(&self, drive: Option<String>) {
        self.calls.lock().unwrap().drive = Some(drive.clone());
        *self.drive.lock().unwrap() = drive;
    }

    fn start_live(&self, each: Box<dyn Fn(Live) + Send>) {
        each(Mock::live());
    }

    fn snapshots(&self) -> Result<Vec<Manifest>, String> {
        Ok(Mock::snaps())
    }

    fn snapshot_take(&self, _reason: &str) -> Result<String, String> {
        Ok("2026-12-20_10-00-00".into())
    }

    fn snapshot_diff(&self, _name: &str) -> Result<Diff, String> {
        Ok(vec![("aod/0x9F".into(), Some(400000), Some(999999999)), ("aod/0xA6".into(), Some(900), Some(1000)), ("aod/0xAF".into(), Some(1), Some(0))])
    }

    fn snapshot_delete(&self, _name: &str) -> Result<(), String> {
        Ok(())
    }

    fn fw_releases(&self) -> Result<Vec<Release>, String> {
        let r = |version: &str, date: &str, release, size: &str, description: &str| Release {
            version: version.into(),
            date: date.into(),
            description: description.into(),
            release,
            size: size.into(),
            url: "https://dlcdnets.asus.com/x.zip".into(),
            sha256: "00".into(),
        };
        Ok(vec![
            r("1817", "2026/12/10", false, "21.4 MBytes", "Beta version\nUpdated AGESA to ComboAM5PI 1.3.0.1e"),
            r("1805", "2026/09/18", true, "21.3 MBytes", "Improved system stability"),
            r("1654", "2026/05/02", true, "20.9 MBytes", "Improved DRAM compatibility"),
        ])
    }

    fn fw_download(&self, release: &Release, progress: &dyn Fn(u64, u64)) -> Result<Checked, String> {
        progress(1, 2);
        Ok(Checked {
            version: release.version.clone(),
            path: format!("D:\\Tools\\BiosTuner\\BiosTunerData\\firmware\\{0}\\{0}.cap", release.version),
            size: 33556480,
            sha256: format!("b210c670{}", "0".repeat(56)),
            sha256_matches: true,
            cap_sha256: "c".repeat(64),
            cap_name: format!("ROG-STRIX-X870-I-GAMING-WIFI-ASUS-{}.CAP", release.version),
            capsule_ok: true,
            board_in_capsule: "ROG-STRIX-X870-I-GAMING-WIFI".into(),
            board_matches: true,
            project: "A5573".into(),
            notes: vec![],
            catalogue: if ["1805", "1817"].contains(&release.version.as_str()) { "built in".into() } else { "made from this file, 2928 settings".into() },
            catalogue_ok: true,
        })
    }

    fn fw_put(&self, checked: &Checked) -> Result<String, String> {
        let mut d = self.on_drive.lock().unwrap();
        if !d.iter().any(|f| f.0 == checked.cap_name) {
            d.push((checked.cap_name.clone(), 33558528));
        }
        Ok(format!("{}\\{}", self.drive.lock().unwrap().clone().unwrap_or_default(), checked.cap_name))
    }

    fn fw_status(&self) -> Result<FwStatus, String> {
        let drive = self.drive.lock().unwrap().clone();
        Ok(FwStatus {
            on_drive: if drive.is_some() { self.on_drive.lock().unwrap().clone() } else { vec![] },
            drive_error: drive.is_none().then(|| "choose a drive in Settings first".into()),
            drive,
            last: None,
            bitlocker: "off or suspended".into(),
        })
    }

    fn fw_remove(&self, name: &str) -> Result<(), String> {
        self.on_drive.lock().unwrap().retain(|f| f.0 != name);
        Ok(())
    }

    fn restart(&self, firmware: bool) -> Result<(), String> {
        self.calls.lock().unwrap().restarted = Some(firmware);
        Ok(())
    }

    fn open_folder(&self, name: &str) -> Result<(), String> {
        self.calls.lock().unwrap().opened.push(name.into());
        Ok(())
    }

    fn pick(&self, what: Pick, _start: Option<String>) -> Option<String> {
        Some(match what {
            Pick::SnapshotFolder => "E:\\BiosTuner snapshots".into(),
            Pick::Catalogue => "C:\\Users\\User\\Downloads\\rog-strix-x870-i-gaming-wifi-bios-1817-settings-catalogue.json".into(),
            Pick::Cmo => "F:\\oc200co.CMO".into(),
        })
    }

    fn copy_text(&self, text: &str) {
        self.calls.lock().unwrap().copied.push(text.into());
    }
}
