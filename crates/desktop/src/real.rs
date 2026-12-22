//! The program's own backend: the BIOS's settings stores, the drive, snapshots and ASUS's BIOS files (the commands
//! of the Tauri app, unchanged). Runs elevated, as reading the firmware variables needs an administrator.

use std::path::PathBuf;
use std::sync::Mutex;

use biostuner_core::catalog::{Available, Catalog};
use biostuner_core::cmo::{self, Edit};
use biostuner_core::drives::{self, Drive};
use biostuner_core::firmware::{self, Checked, Release};
use biostuner_core::live::{self, Live};
use biostuner_core::nvram::Nvram;
use biostuner_core::snapshot::{self, Manifest};
use biostuner_core::state::State as Stores;
use biostuner_core::{carry, catalog, make_catalog, paths, profile_check, sys};

use crate::api::*;

struct Seed {
    info: SeedInfo,
    state: Stores,
    /// The .CMO's own text, used as the template when writing.
    text: Option<Vec<u8>>,
}

pub struct Real {
    cat: Catalog,
    cat_source: String,
    data: Result<PathBuf, String>,
    nv: Result<Box<dyn Nvram>, String>,
    settings: Mutex<Settings>,
    seed: Mutex<Option<Seed>>,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn ferr(e: anyhow::Error) -> String {
    format!("{e:#}")
}

fn file_name(p: &str) -> String {
    PathBuf::from(p).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| p.into())
}

impl Real {
    /// Reads settings.json and the catalogue of the installed BIOS and opens the firmware variables.
    pub fn open() -> Real {
        let data = paths::data_dir().map_err(|e| format!("{e:#}"));
        let settings: Settings = data
            .as_ref()
            .ok()
            .and_then(|d| std::fs::read(d.join("settings.json")).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        #[cfg(windows)]
        let nv: Result<Box<dyn Nvram>, String> =
            biostuner_core::nvram::FirmwareNvram::open().map(|n| Box::new(n) as Box<dyn Nvram>).map_err(|e| format!("{e:#}"));
        #[cfg(not(windows))]
        let nv: Result<Box<dyn Nvram>, String> = Err("Windows only".into());
        let system = sys::system();
        let loaded = Catalog::load_for(&system.bios, &system.board, data.as_ref().ok().map(|d| d.join("catalogues")).as_deref());
        Real { cat: loaded.cat, cat_source: loaded.source, data, nv, settings: Mutex::new(settings), seed: Mutex::new(None) }
    }

    /// Where the window was (physical pixels) and whether it was maximised.
    pub fn window_place(&self) -> Option<(i32, i32, u32, u32, bool)> {
        self.settings.lock().unwrap().window
    }

    fn data(&self) -> Result<PathBuf, String> {
        self.data.clone()
    }

    fn sub(&self, name: &str) -> Result<PathBuf, String> {
        let d = self.data()?.join(name);
        std::fs::create_dir_all(&d).map_err(err)?;
        Ok(d)
    }

    /// The snapshots folder: the chosen one, else BiosTunerData/snapshots.
    fn snap_dir(&self) -> Result<PathBuf, String> {
        match self.settings.lock().unwrap().snapshot_dir.clone() {
            Some(d) => {
                let d = PathBuf::from(d);
                std::fs::create_dir_all(&d).map_err(|e| format!("snapshots folder {}: {e}", d.display()))?;
                Ok(d)
            }
            None => self.sub("snapshots"),
        }
    }

    fn nv(&self) -> Result<&dyn Nvram, String> {
        self.nv.as_ref().map(|b| b.as_ref()).map_err(|e| e.clone())
    }

    /// The chosen drive's folder, if one is chosen and present.
    fn drive_dir(&self) -> Result<PathBuf, String> {
        let d = self.settings.lock().unwrap().drive.clone().ok_or("choose a drive in Settings first (a FAT32 USB drive the BIOS can read)")?;
        let root = drives::root(&d);
        if !root.exists() {
            return Err(format!("drive {d} is not present"));
        }
        Ok(root)
    }

    /// The BIOS versions BiosTuner has a catalogue of for this board (built in, imported or made from a capsule).
    fn catalogue_versions(&self, board: &str) -> Vec<String> {
        let mut v: Vec<String> = Catalog::available(self.sub("catalogues").ok().as_deref())
            .into_iter()
            .filter(|a| a.source == "built in" || catalog::same_board(&a.board, board))
            .map(|a| a.bios)
            .collect();
        v.sort();
        v.dedup();
        v
    }

    /// A snapshot of another BIOS version carried over to the installed one, with the catalogue of its version;
    /// None for a snapshot of the installed version.
    fn carried(&self, dir: &std::path::Path, name: &str, now: &Stores) -> Result<Option<(Catalog, carry::Carry)>, String> {
        carry::from_snapshot(&self.cat, dir, name, now, &sys::system().board, self.sub("catalogues").ok().as_deref()).map_err(ferr)
    }

    fn bios_state(&self) -> Result<Stores, String> {
        Ok(Stores::read(&self.cat, self.nv()?))
    }

    fn seed_values(&self, s: &Seed) -> Result<SeedValues, String> {
        let values = s.state.values(&self.cat).map_err(ferr)?;
        let text_editable = self.cat.items.iter().filter(|i| cmo::number_partner(&self.cat, &s.state, i).is_some()).map(|i| i.id.clone()).collect();
        Ok(SeedValues { seed: s.info.clone(), values, text_editable })
    }

    fn set_seed(&self, info: SeedInfo, state: Stores, text: Option<Vec<u8>>) -> Result<SeedValues, String> {
        let s = Seed { info, state, text };
        let v = self.seed_values(&s)?;
        *self.seed.lock().unwrap() = Some(s);
        Ok(v)
    }
}

impl Api for Real {
    fn info(&self) -> Info {
        let system = sys::system();
        let set = self.settings.lock().unwrap().clone();
        let catalogues = self.catalogue_versions(&system.board);
        Info {
            bios_matches: system.bios == self.cat.bios,
            catalogue_bios: self.cat.bios.clone(),
            system,
            data_dir: self.data().map(|d| d.display().to_string()).unwrap_or_else(|e| e),
            nvram_error: self.nv.as_ref().err().cloned(),
            catalogues,
            catalogue_source: self.cat_source.clone(),
            catalogue_template: self.cat.profile_template.is_some(),
            changes_hidden: set.changes_hidden,
            drive: set.drive,
            snapshot_dir: self.snap_dir().map(|d| d.display().to_string()).unwrap_or_else(|e| e),
            snapshot_custom: set.snapshot_dir.is_some(),
            overview: set.overview,
            guide_hidden: set.guide_hidden,
            notices_closed: set.notices_closed,
            profile_stores: cmo::profile_stores(&self.cat).into_iter().map(|(s, _)| s.to_string()).collect(),
        }
    }

    fn catalog(&self) -> Catalog {
        self.cat.clone()
    }

    fn catalogues(&self) -> Vec<Available> {
        Catalog::available(self.sub("catalogues").ok().as_deref())
    }

    fn catalogue_import(&self, path: &str) -> Result<Imported, String> {
        let system = sys::system();
        let (c, to) = Catalog::import(std::path::Path::new(path), &self.sub("catalogues")?, &system.board).map_err(ferr)?;
        Ok(Imported { bios: c.bios.clone(), items: c.items.len(), path: to.display().to_string(), for_this_bios: c.bios == system.bios })
    }

    fn restart_app(&self) {
        self.save_settings();
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).spawn();
        }
        std::process::exit(0);
    }

    /// Moves the snapshots to another folder (None: back to BiosTunerData/snapshots): each snapshot is copied,
    /// compared and then removed from the old folder; the setting changes once all are moved.
    fn set_snapshot_dir(&self, path: Option<String>) -> Result<String, String> {
        let from = self.snap_dir()?;
        let to = match &path {
            Some(p) => PathBuf::from(p),
            None => self.data()?.join("snapshots"),
        };
        std::fs::create_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
        let same = std::fs::canonicalize(&from).ok() == std::fs::canonicalize(&to).ok();
        if !same {
            snapshot::move_all(&from, &to).map_err(ferr)?;
        }
        self.settings.lock().unwrap().snapshot_dir = path;
        self.save_settings();
        Ok(to.display().to_string())
    }

    fn set_overview(&self, v: serde_json::Value) {
        self.settings.lock().unwrap().overview = Some(v);
        self.save_settings();
    }

    fn close_notice(&self, key: &str) {
        let mut set = self.settings.lock().unwrap();
        if !set.notices_closed.iter().any(|k| k == key) {
            set.notices_closed.push(key.into());
        }
        drop(set);
        self.save_settings();
    }

    fn set_guide_hidden(&self, hidden: bool) {
        self.settings.lock().unwrap().guide_hidden = hidden;
        self.save_settings();
    }

    fn set_changes_hidden(&self, hidden: bool) {
        self.settings.lock().unwrap().changes_hidden = hidden;
        self.save_settings();
    }

    fn set_window(&self, place: (i32, i32, u32, u32, bool)) {
        self.settings.lock().unwrap().window = Some(place);
    }

    fn save_settings(&self) {
        if let Ok(d) = self.data() {
            let s = self.settings.lock().unwrap();
            let _ = std::fs::write(d.join("settings.json"), serde_json::to_vec_pretty(&*s).unwrap_or_default());
        }
    }

    fn values(&self) -> Result<SeedValues, String> {
        if let Some(s) = self.seed.lock().unwrap().as_ref() {
            return self.seed_values(s);
        }
        self.seed_bios()
    }

    fn seed_bios(&self) -> Result<SeedValues, String> {
        let state = self.bios_state()?;
        let info = SeedInfo { kind: "bios".into(), label: format!("BIOS {}", sys::system().bios), path: None, board: None, board_matches: true, differs_from_bios: 0, carry: None };
        self.set_seed(info, state, None)
    }

    /// Starting point: an ASUS .CMO profile (settings outside the profile's stores come from the BIOS).
    fn seed_cmo(&self, path: &str) -> Result<SeedValues, String> {
        let c = cmo::parse(&std::fs::read(path).map_err(err)?).map_err(ferr)?;
        let now = self.bios_state()?;
        let mut state = now.clone();
        state.stores.extend(c.state(&self.cat).stores);
        let board_matches = c.board.eq_ignore_ascii_case(&firmware::model_of(&sys::system().board));
        let info = SeedInfo {
            carry: None,
            kind: "cmo".into(),
            label: file_name(path),
            path: Some(path.into()),
            differs_from_bios: cmo::differences(&self.cat, &now, &state).len(),
            board: Some(c.board),
            board_matches,
        };
        self.set_seed(info, state, Some(c.text))
    }

    /// Starting point: a snapshot. One of another BIOS version (taken before an update) is read with the catalogue
    /// of its version and its settings are carried over to the installed one (carry.rs).
    fn seed_snapshot(&self, name: &str) -> Result<SeedValues, String> {
        let now = self.bios_state()?;
        let dir = self.snap_dir()?;
        if let Some((old, c)) = self.carried(&dir, name, &now)? {
            let info = SeedInfo {
                kind: "snapshot".into(),
                label: format!("snapshot {name} (BIOS {})", old.bios),
                path: None,
                differs_from_bios: cmo::differences(&self.cat, &now, &c.state).len(),
                board: None,
                board_matches: true,
                carry: Some(CarryReport {
                    from_bios: old.bios.clone(),
                    to_bios: self.cat.bios.clone(),
                    carried: c.carried.iter().map(|x| (x.prompt.clone(), x.value.clone())).collect(),
                    left: c.left.iter().map(|x| (x.prompt.clone(), x.value.clone(), x.why.clone())).collect(),
                }),
            };
            return self.set_seed(info, c.state, None);
        }
        let mut state = now.clone();
        state.stores.extend(snapshot::load(&self.cat, &dir, name).map_err(ferr)?.stores);
        let info = SeedInfo {
            kind: "snapshot".into(),
            label: format!("snapshot {name}"),
            path: None,
            differs_from_bios: cmo::differences(&self.cat, &now, &state).len(),
            board: None,
            board_matches: true,
            carry: None,
        };
        self.set_seed(info, state, None)
    }

    /// Writes the starting point with `edits` as NAME.CMO to the chosen drive (and a copy in BiosTunerData/profiles).
    fn write_cmo(&self, name: &str, edits: &[Edit], replace: bool) -> Result<Written, String> {
        cmo::check_name(name).map_err(ferr)?;
        let dir = self.drive_dir()?;
        let target = dir.join(format!("{name}.CMO"));
        if target.exists() && !replace {
            return Err(format!("{} exists already", target.display()));
        }
        let guard = self.seed.lock().unwrap();
        let seed = guard.as_ref().ok_or("nothing read yet")?;
        let state = cmo::edit(&self.cat, &seed.state, edits).map_err(ferr)?;
        let profiles = self.sub("profiles")?;
        let mut others = cmo::files_in(&dir);
        others.extend(cmo::files_in(&profiles));
        let (template, _source) = cmo::choose_template(&self.cat, &state, seed.text.as_deref(), &others).map_err(ferr)?;
        let bytes = cmo::render(&self.cat, &template, &state).map_err(ferr)?;
        std::fs::write(&target, &bytes).map_err(|e| format!("write {}: {e}", target.display()))?;
        if std::fs::read(&target).map_err(err)? != bytes {
            return Err(format!("{} does not read back the same", target.display()));
        }
        std::fs::write(profiles.join(format!("{name}.CMO")), &bytes).map_err(err)?;
        let now = self.bios_state()?;
        // What the profile changes against the BIOS now, kept to check it after it was loaded.
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        profile_check::save(&profiles, &profile_check::record(&self.cat, name, &bytes, &now, &state, secs)).map_err(ferr)?;
        Ok(Written { path: target.display().to_string(), differs_from_bios: cmo::differences(&self.cat, &now, &state).len() })
    }

    /// .CMO profiles on the chosen drive and in BiosTunerData/profiles.
    fn profiles(&self) -> Result<Vec<ProfileFile>, String> {
        let mut out = Vec::new();
        let mut places: Vec<(PathBuf, &str)> = vec![];
        if let Ok(d) = self.drive_dir() {
            places.push((d, "drive"));
        }
        let saved = self.sub("profiles")?;
        places.push((saved.clone(), "saved"));
        let now = self.bios_state().ok();
        for (dir, place) in places {
            for p in cmo::files_in(&dir) {
                let meta = std::fs::metadata(&p).ok();
                let bytes = std::fs::read(&p).ok();
                let parsed = bytes.as_ref().and_then(|b| cmo::parse(b).ok());
                let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                // The record of a profile BiosTuner wrote, for this file or an identical copy of it.
                let check = profile_check::load(&saved, &name)
                    .filter(|r| bytes.as_ref().is_some_and(|b| firmware::sha256_hex(b) == r.sha256))
                    .zip(now.as_ref())
                    .map(|(r, now)| {
                        let c = profile_check::check(&self.cat, &r, now);
                        ProfileCheck {
                            outcome: serde_json::to_value(c.outcome).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default(),
                            summary: c.summary(&r.bios),
                            written: r.written,
                            bios: r.bios.clone(),
                            total: c.total,
                            missing: c.not_in_bios.into_iter().map(|n| (n.change.prompt, n.change.to, n.now)).collect(),
                        }
                    });
                out.push(ProfileFile {
                    check,
                    name,
                    path: p.display().to_string(),
                    place: place.into(),
                    size: meta.as_ref().map(|m| m.len()).unwrap_or(0),
                    modified: meta.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0),
                    differs_from_bios: match (&parsed, &now) {
                        (Some(c), Some(now)) => {
                            let mut s = now.clone();
                            s.stores.extend(c.state(&self.cat).stores);
                            Some(cmo::differences(&self.cat, now, &s).len())
                        }
                        _ => None,
                    },
                    board: parsed.as_ref().map(|c| c.board.clone()),
                    readable: parsed.is_some(),
                });
            }
        }
        Ok(out)
    }

    fn drives(&self) -> Vec<Drive> {
        drives::list()
    }

    fn set_drive(&self, drive: Option<String>) {
        self.settings.lock().unwrap().drive = drive;
        self.save_settings();
    }

    /// Windows collects the counters once a second and signals; each sample goes to `each`.
    fn start_live(&self, each: Box<dyn Fn(Live) + Send>) {
        std::thread::spawn(move || {
            let fail = |e: anyhow::Error| each(Live { note: format!("{e:#}"), ..Default::default() });
            let mut s = match live::Sampler::new(1) {
                Ok(s) => s,
                Err(e) => return fail(e),
            };
            loop {
                match s.next() {
                    Ok(l) => each(l),
                    Err(e) => return fail(e),
                }
            }
        });
    }

    fn snapshots(&self) -> Result<Vec<Manifest>, String> {
        Ok(snapshot::list(&self.snap_dir()?))
    }

    fn snapshot_take(&self, reason: &str) -> Result<String, String> {
        let s = self.bios_state()?;
        snapshot::take(&self.cat, &s, &self.snap_dir()?, reason).map_err(err)
    }

    /// Every setting that differs between a snapshot and now: (id, then, now). For a snapshot of another BIOS
    /// version: the settings it carries over, with their values in the installed version.
    fn snapshot_diff(&self, name: &str) -> Result<Diff, String> {
        let now = self.bios_state()?;
        let dir = self.snap_dir()?;
        let then = match self.carried(&dir, name, &now)? {
            Some((_, c)) => {
                let ids: std::collections::HashSet<String> = c.carried.into_iter().map(|x| x.id).collect();
                return Ok(self.cat.items.iter().filter(|i| ids.contains(&i.id)).map(|i| (i.id.clone(), c.state.value(i), now.value(i))).collect());
            }
            None => snapshot::load(&self.cat, &dir, name).map_err(err)?,
        };
        Ok(self
            .cat
            .items
            .iter()
            .filter(|i| !i.internal)
            .filter_map(|i| {
                let (a, b) = (then.value(i), now.value(i));
                (a != b).then(|| (i.id.clone(), a, b))
            })
            .collect())
    }

    fn snapshot_delete(&self, name: &str) -> Result<(), String> {
        snapshot::delete(&self.snap_dir()?, name).map_err(err)
    }

    fn fw_releases(&self) -> Result<Vec<Release>, String> {
        firmware::releases(&sys::system().board).map_err(ferr)
    }

    /// Downloads a version from ASUS and checks it (SHA-256, capsule, board); a capsule that passed gives the
    /// settings catalogue of its version when BiosTuner has none.
    fn fw_download(&self, release: &Release, progress: &dyn Fn(u64, u64)) -> Result<Checked, String> {
        let dir = self.sub("firmware")?;
        let board = sys::system().board;
        let mut c = firmware::download(release, &board, &dir, progress).map_err(ferr)?;
        if c.ok() {
            let cap = std::fs::read(&c.path).map_err(err)?;
            (c.catalogue, c.catalogue_ok) = make_catalog::for_version(&cap, &c.version, &board, &self.sub("catalogues")?);
        }
        Ok(c)
    }

    /// Copies a checked .CAP to the chosen drive for EZ Flash; a snapshot of the settings is taken first (a BIOS
    /// update sets them back to their defaults).
    fn fw_put(&self, checked: &Checked) -> Result<String, String> {
        let dir = self.drive_dir()?;
        let s = self.bios_state()?;
        snapshot::take(&self.cat, &s, &self.snap_dir()?, &format!("before the BIOS update to {}", checked.version)).map_err(err)?;
        firmware::put_on_drive(checked, &self.sub("firmware")?, &dir).map(|p| p.display().to_string()).map_err(ferr)
    }

    fn fw_status(&self) -> Result<FwStatus, String> {
        let (on_drive, drive_error) = match self.drive_dir() {
            Ok(d) => (firmware::caps_in(&d), None),
            Err(e) => (vec![], Some(e)),
        };
        let bitlocker = match sys::bitlocker_on() {
            Some(true) => "on: suspend it before flashing, or have the recovery key at hand",
            Some(false) => "off or suspended",
            None => "state unknown",
        };
        Ok(FwStatus {
            on_drive,
            drive: self.settings.lock().unwrap().drive.clone(),
            drive_error,
            last: self.nv().ok().and_then(|n| firmware::last_result(n).ok().flatten()),
            bitlocker: bitlocker.into(),
        })
    }

    /// Removes a BIOS file from the chosen drive (only a .CAP in its top folder).
    fn fw_remove(&self, name: &str) -> Result<(), String> {
        if !name.to_uppercase().ends_with(".CAP") || name.contains(['\\', '/', ':']) {
            return Err("not a BIOS file name".into());
        }
        std::fs::remove_file(self.drive_dir()?.join(name)).map_err(err)
    }

    fn restart(&self, firmware: bool) -> Result<(), String> {
        sys::restart(firmware).map_err(err)
    }

    fn open_folder(&self, name: &str) -> Result<(), String> {
        let d = match name {
            "" => self.data()?,
            "drive" => self.drive_dir()?,
            "snapshots" => self.snap_dir()?,
            n => self.sub(n)?,
        };
        std::process::Command::new("explorer.exe").arg(d).spawn().map_err(err)?;
        Ok(())
    }

    #[cfg(windows)]
    fn pick(&self, what: Pick, start: Option<String>) -> Option<String> {
        let mut d = rfd::FileDialog::new();
        if let Some(s) = start {
            d = d.set_directory(s);
        }
        let p = match what {
            Pick::Cmo => d.set_title("Start from an ASUS profile").add_filter("ASUS BIOS profile", &["CMO", "cmo"]).pick_file(),
            Pick::Catalogue => d.set_title("Import a settings catalogue").add_filter("BiosTuner settings catalogue", &["json"]).pick_file(),
            Pick::SnapshotFolder => d.set_title("Folder for snapshots").pick_folder(),
        };
        p.map(|p| p.display().to_string())
    }

    #[cfg(not(windows))]
    fn pick(&self, _what: Pick, _start: Option<String>) -> Option<String> {
        None
    }

    #[cfg(windows)]
    fn copy_text(&self, text: &str) {
        if let Ok(mut c) = arboard::Clipboard::new() {
            let _ = c.set_text(text.to_string());
        }
    }

    #[cfg(not(windows))]
    fn copy_text(&self, _text: &str) {}
}
