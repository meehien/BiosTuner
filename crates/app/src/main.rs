#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! BiosTuner desktop app (Windows only): the core behind a frameless Tauri window. Runs elevated (its manifest asks
//! for it) as reading the BIOS's settings needs the firmware privilege of an administrator.
//!
//! The app reads every setting (from the BIOS, a .CMO or a snapshot: the starting point), lets them be changed, and
//! writes the result as an ASUS .CMO profile to the drive chosen in Settings; the BIOS loads it in Tool > ASUS User
//! Profile > Load from USB. BIOS files downloaded from ASUS go to the same drive for EZ Flash 3. Nothing is written
//! into the BIOS from Windows.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager, State};

use biostuner_core::catalog::Catalog;
use biostuner_core::nvram::Nvram;
use biostuner_core::state::State as Stores;
use biostuner_core::{cmo, drives, firmware, live, paths, snapshot, sys};

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct Settings {
    window: Option<(i32, i32, u32, u32, bool)>,
    changes_hidden: bool,
    /// The drive profiles and BIOS files are put on ("F:").
    drive: Option<String>,
    /// Where snapshots are kept (None: BiosTunerData/snapshots). The CLI reads it too (paths::snapshots_dir).
    snapshot_dir: Option<String>,
    /// The overview: { cards: ["bios", ..., "form:<page id>"], layouts: { "<columns>": { id: [row, col] } } } (the
    /// page reads and writes it; an older plain list of ids is read as the cards in reading order). None: the default.
    overview: Option<serde_json::Value>,
    /// The "how it works" strip on the overview is closed.
    guide_hidden: bool,
}

/// What the values shown come from.
#[derive(Clone, Serialize)]
struct SeedInfo {
    /// "bios", "cmo" or "snapshot"
    kind: String,
    /// "BIOS 1805", "oc200co.CMO", "snapshot 2026-12-19_18-33-17"
    label: String,
    path: Option<String>,
    /// When it was read (UNIX seconds).
    read_at: u64,
    /// The board a .CMO was saved on, and whether it is this board.
    board: Option<String>,
    board_matches: bool,
    /// Shown settings of the profile's stores that differ from the BIOS now.
    differs_from_bios: usize,
}

struct Seed {
    info: SeedInfo,
    state: Stores,
    /// The .CMO's own text, used as the template when writing.
    text: Option<Vec<u8>>,
}

struct AppState {
    cat: Catalog,
    /// The catalogue as the page reads it, and where it came from ("built in" or an imported file).
    cat_json: String,
    cat_source: String,
    data: Result<PathBuf, String>,
    nv: Result<Box<dyn Nvram>, String>,
    settings: Mutex<Settings>,
    seed: Mutex<Option<Seed>>,
    /// The latest CPU readings (Windows' counters, one sample a second, see live.rs).
    live: std::sync::Arc<Mutex<live::Live>>,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn ferr(e: anyhow::Error) -> String {
    format!("{e:#}")
}

fn data(st: &AppState) -> Result<PathBuf, String> {
    st.data.clone()
}

fn sub(st: &AppState, name: &str) -> Result<PathBuf, String> {
    let d = data(st)?.join(name);
    std::fs::create_dir_all(&d).map_err(err)?;
    Ok(d)
}

/// The snapshots folder: the chosen one, else BiosTunerData/snapshots.
fn snap_dir(st: &AppState) -> Result<PathBuf, String> {
    match st.settings.lock().unwrap().snapshot_dir.clone() {
        Some(d) => {
            let d = PathBuf::from(d);
            std::fs::create_dir_all(&d).map_err(|e| format!("snapshots folder {}: {e}", d.display()))?;
            Ok(d)
        }
        None => sub(st, "snapshots"),
    }
}

fn nv<'a>(st: &'a AppState) -> Result<&'a dyn Nvram, String> {
    st.nv.as_ref().map(|b| b.as_ref()).map_err(|e| e.clone())
}

fn save_settings(st: &AppState) {
    if let Ok(d) = data(st) {
        let s = st.settings.lock().unwrap();
        let _ = std::fs::write(d.join("settings.json"), serde_json::to_vec_pretty(&*s).unwrap_or_default());
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn file_name(p: &str) -> String {
    PathBuf::from(p).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| p.into())
}

/// The chosen drive's folder, if one is chosen and present.
fn drive_dir(st: &AppState) -> Result<PathBuf, String> {
    let d = st.settings.lock().unwrap().drive.clone().ok_or("choose a drive in Settings first (a FAT32 USB drive the BIOS can read)")?;
    let root = drives::root(&d);
    if !root.exists() {
        return Err(format!("drive {d} is not present"));
    }
    Ok(root)
}

#[derive(Serialize)]
struct Info {
    system: sys::System,
    bios_matches: bool,
    catalogue_bios: String,
    catalogue_board: String,
    data_dir: String,
    nvram_error: Option<String>,
    unreadable: Vec<String>,
    catalogues: Vec<&'static str>,
    /// "built in" or the imported catalogue file in use.
    catalogue_source: String,
    catalogue_template: bool,
    changes_hidden: bool,
    drive: Option<String>,
    snapshot_dir: String,
    /// The snapshots folder is one the user chose.
    snapshot_custom: bool,
    overview: Option<serde_json::Value>,
    guide_hidden: bool,
    /// Stores a .CMO carries (settings outside them are shown only).
    profile_stores: Vec<String>,
}

#[tauri::command]
fn info(st: State<'_, AppState>) -> Info {
    let system = sys::system();
    let unreadable = match nv(&st) {
        Ok(n) => Stores::read(&st.cat, n).missing.into_iter().filter(|(_, why)| why != "not present").map(|(k, v)| format!("{k}: {v}")).collect(),
        Err(_) => vec![],
    };
    let set = st.settings.lock().unwrap().clone();
    Info {
        bios_matches: system.bios == st.cat.bios,
        catalogue_bios: st.cat.bios.clone(),
        catalogue_board: st.cat.board.clone(),
        system,
        data_dir: data(&st).map(|d| d.display().to_string()).unwrap_or_else(|e| e),
        nvram_error: st.nv.as_ref().err().cloned(),
        unreadable,
        catalogues: Catalog::versions(),
        catalogue_source: st.cat_source.clone(),
        catalogue_template: st.cat.profile_template.is_some(),
        changes_hidden: set.changes_hidden,
        drive: set.drive,
        snapshot_dir: snap_dir(&st).map(|d| d.display().to_string()).unwrap_or_else(|e| e),
        snapshot_custom: set.snapshot_dir.is_some(),
        overview: set.overview,
        guide_hidden: set.guide_hidden,
        profile_stores: cmo::profile_stores(&st.cat).into_iter().map(|(s, _)| s.to_string()).collect(),
    }
}

/// The whole catalogue of the installed BIOS (JSON text; parsed once by the UI).
#[tauri::command]
fn catalog(st: State<'_, AppState>) -> String {
    st.cat_json.clone()
}

/// The catalogues BiosTuner can use (built in and imported).
#[tauri::command]
fn catalogues(st: State<'_, AppState>) -> Vec<biostuner_core::catalog::Available> {
    Catalog::available(sub(&st, "catalogues").ok().as_deref())
}

#[derive(Serialize)]
struct Imported {
    bios: String,
    board: String,
    items: usize,
    path: String,
    /// It is for the installed BIOS: BiosTuner uses it after a restart of the app.
    for_this_bios: bool,
}

/// Checks a catalogue file and copies it into BiosTunerData/catalogues.
#[tauri::command]
fn catalogue_import(st: State<'_, AppState>, path: String) -> Result<Imported, String> {
    let system = sys::system();
    let (c, to) = Catalog::import(std::path::Path::new(&path), &sub(&st, "catalogues")?, &system.board).map_err(ferr)?;
    Ok(Imported { bios: c.bios.clone(), board: c.board.clone(), items: c.items.len(), path: to.display().to_string(), for_this_bios: c.bios == system.bios })
}

/// Starts BiosTuner again (to use an imported catalogue).
#[tauri::command]
fn restart_app(app: tauri::AppHandle) {
    save_settings(&app.state::<AppState>());
    app.restart();
}

/// Moves the snapshots to another folder (None: back to BiosTunerData/snapshots): each snapshot is copied, compared
/// and then removed from the old folder; the setting changes once all are moved.
#[tauri::command]
fn set_snapshot_dir(st: State<'_, AppState>, path: Option<String>) -> Result<String, String> {
    let from = snap_dir(&st)?;
    let to = match &path {
        Some(p) => PathBuf::from(p),
        None => data(&st)?.join("snapshots"),
    };
    std::fs::create_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
    let same = std::fs::canonicalize(&from).ok() == std::fs::canonicalize(&to).ok();
    if !same {
        snapshot::move_all(&from, &to).map_err(ferr)?;
    }
    st.settings.lock().unwrap().snapshot_dir = path;
    save_settings(&st);
    Ok(to.display().to_string())
}

/// The overview's cards and their cells.
#[tauri::command]
fn set_overview(st: State<'_, AppState>, cards: serde_json::Value) {
    st.settings.lock().unwrap().overview = Some(cards);
    save_settings(&st);
}

#[tauri::command]
fn set_guide_hidden(st: State<'_, AppState>, hidden: bool) {
    st.settings.lock().unwrap().guide_hidden = hidden;
    save_settings(&st);
}

#[derive(Serialize)]
struct SeedValues {
    seed: SeedInfo,
    values: biostuner_core::state::Values,
    /// ASUS text fields that can be changed (they have a number partner with the plain mapping).
    text_editable: Vec<String>,
}

fn seed_values(st: &AppState, s: &Seed) -> Result<SeedValues, String> {
    let values = s.state.values(&st.cat).map_err(ferr)?;
    let text_editable = st.cat.items.iter().filter(|i| cmo::number_partner(&st.cat, &s.state, i).is_some()).map(|i| i.id.clone()).collect();
    Ok(SeedValues { seed: s.info.clone(), values, text_editable })
}

fn set_seed(st: &AppState, info: SeedInfo, state: Stores, text: Option<Vec<u8>>) -> Result<SeedValues, String> {
    let s = Seed { info, state, text };
    let v = seed_values(st, &s)?;
    *st.seed.lock().unwrap() = Some(s);
    Ok(v)
}

fn bios_state(st: &AppState) -> Result<Stores, String> {
    Ok(Stores::read(&st.cat, nv(st)?))
}

/// The values of the starting point (read from the BIOS the first time).
#[tauri::command]
fn values(st: State<'_, AppState>) -> Result<SeedValues, String> {
    if let Some(s) = st.seed.lock().unwrap().as_ref() {
        return seed_values(&st, s);
    }
    seed_bios(st)
}

/// Starting point: the BIOS's settings as they are now.
#[tauri::command]
fn seed_bios(st: State<'_, AppState>) -> Result<SeedValues, String> {
    let state = bios_state(&st)?;
    let info = SeedInfo { kind: "bios".into(), label: format!("BIOS {}", sys::system().bios), path: None, read_at: now_secs(), board: None, board_matches: true, differs_from_bios: 0 };
    set_seed(&st, info, state, None)
}

/// Starting point: an ASUS .CMO profile (settings outside the profile's stores come from the BIOS).
#[tauri::command]
fn seed_cmo(st: State<'_, AppState>, path: String) -> Result<SeedValues, String> {
    let c = cmo::parse(&std::fs::read(&path).map_err(err)?).map_err(ferr)?;
    let now = bios_state(&st)?;
    let mut state = now.clone();
    state.stores.extend(c.state(&st.cat).stores);
    let board_matches = c.board.eq_ignore_ascii_case(&firmware::model_of(&sys::system().board));
    let info = SeedInfo {
        kind: "cmo".into(),
        label: file_name(&path),
        path: Some(path),
        read_at: now_secs(),
        differs_from_bios: cmo::differences(&st.cat, &now, &state).len(),
        board: Some(c.board),
        board_matches,
    };
    set_seed(&st, info, state, Some(c.text))
}

/// Starting point: a snapshot BiosTuner took.
#[tauri::command]
fn seed_snapshot(st: State<'_, AppState>, name: String) -> Result<SeedValues, String> {
    let now = bios_state(&st)?;
    let mut state = now.clone();
    state.stores.extend(snapshot::load(&st.cat, &snap_dir(&st)?, &name).map_err(ferr)?.stores);
    let info = SeedInfo {
        kind: "snapshot".into(),
        label: format!("snapshot {name}"),
        path: None,
        read_at: now_secs(),
        differs_from_bios: cmo::differences(&st.cat, &now, &state).len(),
        board: None,
        board_matches: true,
    };
    set_seed(&st, info, state, None)
}

#[derive(Serialize)]
struct Written {
    path: String,
    copy: String,
    size: usize,
    template: String,
    /// Shown settings the profile changes against the BIOS now.
    differs_from_bios: usize,
}

/// Writes the starting point with `edits` as NAME.CMO to the chosen drive (and a copy in BiosTunerData/profiles).
#[tauri::command]
fn write_cmo(st: State<'_, AppState>, name: String, edits: Vec<cmo::Edit>, replace: bool) -> Result<Written, String> {
    cmo::check_name(&name).map_err(ferr)?;
    let dir = drive_dir(&st)?;
    let target = dir.join(format!("{name}.CMO"));
    if target.exists() && !replace {
        return Err(format!("{} exists already", target.display()));
    }
    let guard = st.seed.lock().unwrap();
    let seed = guard.as_ref().ok_or("nothing read yet")?;
    let state = cmo::edit(&st.cat, &seed.state, &edits).map_err(ferr)?;
    let profiles = sub(&st, "profiles")?;
    let mut others = cmo::files_in(&dir);
    others.extend(cmo::files_in(&profiles));
    let (template, source) = cmo::choose_template(&st.cat, &state, seed.text.as_deref(), &others).map_err(ferr)?;
    let bytes = cmo::render(&st.cat, &template, &state).map_err(ferr)?;
    std::fs::write(&target, &bytes).map_err(|e| format!("write {}: {e}", target.display()))?;
    if std::fs::read(&target).map_err(err)? != bytes {
        return Err(format!("{} does not read back the same", target.display()));
    }
    let copy = profiles.join(format!("{name}.CMO"));
    std::fs::write(&copy, &bytes).map_err(err)?;
    let now = bios_state(&st)?;
    Ok(Written {
        path: target.display().to_string(),
        copy: copy.display().to_string(),
        size: bytes.len(),
        template: source,
        differs_from_bios: cmo::differences(&st.cat, &now, &state).len(),
    })
}

#[derive(Serialize)]
struct ProfileFile {
    name: String,
    path: String,
    /// "drive" or "saved" (BiosTunerData/profiles)
    place: String,
    size: u64,
    modified: u64,
    board: Option<String>,
    readable: bool,
    /// Shown settings of the profile's stores that differ from the BIOS now (0: the BIOS holds this profile).
    differs_from_bios: Option<usize>,
}

/// .CMO profiles on the chosen drive and in BiosTunerData/profiles, newest first.
#[tauri::command]
fn profiles(st: State<'_, AppState>) -> Result<Vec<ProfileFile>, String> {
    let mut out = Vec::new();
    let mut places: Vec<(PathBuf, &str)> = vec![];
    if let Ok(d) = drive_dir(&st) {
        places.push((d, "drive"));
    }
    places.push((sub(&st, "profiles")?, "saved"));
    let now = bios_state(&st).ok();
    for (dir, place) in places {
        for p in cmo::files_in(&dir) {
            let meta = std::fs::metadata(&p).ok();
            let parsed = std::fs::read(&p).ok().and_then(|b| cmo::parse(&b).ok());
            out.push(ProfileFile {
                name: p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                path: p.display().to_string(),
                place: place.into(),
                size: meta.as_ref().map(|m| m.len()).unwrap_or(0),
                modified: meta.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0),
                differs_from_bios: match (&parsed, &now) {
                    (Some(c), Some(now)) => {
                        let mut s = now.clone();
                        s.stores.extend(c.state(&st.cat).stores);
                        Some(cmo::differences(&st.cat, now, &s).len())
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

/// Drives the profiles and BIOS files can go to.
#[tauri::command]
fn drives() -> Vec<drives::Drive> {
    drives::list()
}

#[tauri::command]
fn set_drive(st: State<'_, AppState>, drive: Option<String>) {
    st.settings.lock().unwrap().drive = drive;
    save_settings(&st);
}

/// The latest CPU readings; the page also gets each new sample as the "live" event.
#[tauri::command]
fn live_now(st: State<'_, AppState>) -> live::Live {
    st.live.lock().unwrap().clone()
}

#[tauri::command]
fn snapshots(st: State<'_, AppState>) -> Result<Vec<snapshot::Manifest>, String> {
    Ok(snapshot::list(&snap_dir(&st)?))
}

#[tauri::command]
fn snapshot_take(st: State<'_, AppState>, reason: String) -> Result<String, String> {
    let s = bios_state(&st)?;
    snapshot::take(&st.cat, &s, &snap_dir(&st)?, &reason).map_err(err)
}

/// Every setting that differs between a snapshot and now: (id, then, now).
#[tauri::command]
fn snapshot_diff(st: State<'_, AppState>, name: String) -> Result<Vec<(String, Option<u64>, Option<u64>)>, String> {
    let now = bios_state(&st)?;
    let then = snapshot::load(&st.cat, &snap_dir(&st)?, &name).map_err(err)?;
    Ok(st.cat.items.iter().filter_map(|i| {
        let (a, b) = (then.value(i), now.value(i));
        (a != b).then(|| (i.id.clone(), a, b))
    }).collect())
}

#[tauri::command]
fn snapshot_delete(st: State<'_, AppState>, name: String) -> Result<(), String> {
    snapshot::delete(&snap_dir(&st)?, &name).map_err(err)
}

// ---- BIOS updates

#[tauri::command]
async fn fw_releases() -> Result<Vec<firmware::Release>, String> {
    let board = sys::system().board;
    tauri::async_runtime::spawn_blocking(move || firmware::releases(&board).map_err(ferr)).await.map_err(err)?
}

/// Downloads a version from ASUS and checks it (SHA-256, capsule, board). Progress as "fw-progress" events.
#[tauri::command]
async fn fw_download(app: tauri::AppHandle, release: firmware::Release) -> Result<firmware::Checked, String> {
    let dir = sub(&app.state::<AppState>(), "firmware")?;
    let board = sys::system().board;
    let h = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        firmware::download(&release, &board, &dir, &|done, total| {
            let _ = h.emit("fw-progress", (done, total));
        })
        .map_err(ferr)
    })
    .await
    .map_err(err)?
}

/// Copies a checked .CAP to the chosen drive for EZ Flash; a snapshot of the settings is taken first (a BIOS update
/// sets them back to their defaults).
#[tauri::command]
fn fw_put(st: State<'_, AppState>, checked: firmware::Checked) -> Result<String, String> {
    let dir = drive_dir(&st)?;
    let s = bios_state(&st)?;
    snapshot::take(&st.cat, &s, &snap_dir(&st)?, &format!("before the BIOS update to {}", checked.version)).map_err(err)?;
    firmware::put_on_drive(&checked, &sub(&st, "firmware")?, &dir).map(|p| p.display().to_string()).map_err(ferr)
}

#[derive(Serialize)]
struct FwStatus {
    installed: String,
    /// BIOS files on the chosen drive: (name, size).
    on_drive: Vec<(String, u64)>,
    drive: Option<String>,
    drive_error: Option<String>,
    last: Option<firmware::CapsuleResult>,
    bitlocker: String,
}

#[tauri::command]
fn fw_status(st: State<'_, AppState>) -> Result<FwStatus, String> {
    let (on_drive, drive_error) = match drive_dir(&st) {
        Ok(d) => (firmware::caps_in(&d), None),
        Err(e) => (vec![], Some(e)),
    };
    let bitlocker = match sys::bitlocker_on() {
        Some(true) => "on: suspend it before flashing, or have the recovery key at hand",
        Some(false) => "off or suspended",
        None => "state unknown",
    };
    Ok(FwStatus {
        installed: sys::system().bios,
        on_drive,
        drive: st.settings.lock().unwrap().drive.clone(),
        drive_error,
        last: nv(&st).ok().and_then(|n| firmware::last_result(n).ok().flatten()),
        bitlocker: bitlocker.into(),
    })
}

/// Removes a BIOS file from the chosen drive (only a .CAP in its top folder).
#[tauri::command]
fn fw_remove(st: State<'_, AppState>, name: String) -> Result<(), String> {
    if !name.to_uppercase().ends_with(".CAP") || name.contains(['\\', '/', ':']) {
        return Err("not a BIOS file name".into());
    }
    std::fs::remove_file(drive_dir(&st)?.join(name)).map_err(err)
}

#[tauri::command]
fn set_changes_hidden(st: State<'_, AppState>, hidden: bool) {
    st.settings.lock().unwrap().changes_hidden = hidden;
    save_settings(&st);
}

#[tauri::command]
fn restart(firmware: bool) -> Result<(), String> {
    sys::restart(firmware).map_err(err)
}

#[tauri::command]
fn open_folder(st: State<'_, AppState>, name: String) -> Result<(), String> {
    let d = match name.as_str() {
        "" => data(&st)?,
        "drive" => drive_dir(&st)?,
        "snapshots" => snap_dir(&st)?,
        n => sub(&st, n)?,
    };
    std::process::Command::new("explorer.exe").arg(d).spawn().map_err(err)?;
    Ok(())
}

fn remember_place(app: &tauri::AppHandle) {
    let st = app.state::<AppState>();
    if let Some(w) = app.get_webview_window("main") {
        let max = w.is_maximized().unwrap_or(false);
        if let (Ok(p), Ok(s)) = (w.outer_position(), w.inner_size()) {
            let mut set = st.settings.lock().unwrap();
            let keep = set.window.filter(|_| max);
            set.window = Some(match keep {
                Some((x, y, wd, h, _)) => (x, y, wd, h, true),
                None => (p.x, p.y, s.width, s.height, max),
            });
        }
    }
}

fn main() {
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
    let place = settings.window;
    let system = sys::system();
    let loaded = Catalog::load_for(&system.bios, &system.board, data.as_ref().ok().map(|d| d.join("catalogues")).as_deref());

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            cat: loaded.cat,
            cat_json: loaded.json,
            cat_source: loaded.source,
            data: data.clone(),
            nv,
            settings: Mutex::new(settings),
            seed: Mutex::new(None),
            live: Default::default(),
        })
        .setup(move |app| {
            // CPU readings: Windows collects the counters once a second and signals; each sample goes to the page.
            {
                let shared = app.state::<AppState>().live.clone();
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    let fail = |e: anyhow::Error| *shared.lock().unwrap() = live::Live { note: format!("{e:#}"), ..Default::default() };
                    let mut s = match live::Sampler::new(1) {
                        Ok(s) => s,
                        Err(e) => return fail(e),
                    };
                    loop {
                        match s.next() {
                            Ok(l) => {
                                *shared.lock().unwrap() = l.clone();
                                let _ = handle.emit("live", l);
                            }
                            Err(e) => return fail(e),
                        }
                    }
                });
            }
            // Frameless: the title bar is part of the page; with the shadow Windows 11 draws the rounded corners and
            // the border. The web view keeps its profile in BiosTunerData so that nothing goes to %LOCALAPPDATA%.
            let mut b = tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::App("index.html".into()))
                .title("BiosTuner")
                .decorations(false)
                .shadow(true)
                .theme(Some(tauri::Theme::Dark))
                .visible(false)
                .inner_size(1360.0, 860.0)
                .min_inner_size(1080.0, 680.0)
                // Tauri's file-drop handler swallows the page's drag events on Windows; BiosTuner takes no dropped files.
                .disable_drag_drop_handler();
            if let Ok(d) = &data {
                b = b.data_directory(d.join("webview"));
            }
            let w = b.build()?;
            match place {
                Some((x, y, wd, h, max)) => {
                    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
                    let _ = w.set_size(tauri::PhysicalSize::new(wd, h));
                    if max {
                        let _ = w.maximize();
                    }
                }
                None => {
                    let _ = w.center();
                }
            }
            let h = app.handle().clone();
            w.on_window_event(move |e| match e {
                tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => remember_place(&h),
                tauri::WindowEvent::CloseRequested { .. } => save_settings(&h.state::<AppState>()),
                _ => {}
            });
            w.show()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            info,
            catalog,
            catalogues,
            catalogue_import,
            restart_app,
            set_snapshot_dir,
            set_overview,
            set_guide_hidden,
            values,
            seed_bios,
            seed_cmo,
            seed_snapshot,
            write_cmo,
            profiles,
            drives,
            set_drive,
            live_now,
            snapshots,
            snapshot_take,
            snapshot_diff,
            snapshot_delete,
            fw_releases,
            fw_download,
            fw_put,
            fw_status,
            fw_remove,
            set_changes_hidden,
            restart,
            open_folder,
        ])
        .run(tauri::generate_context!())
        .expect("BiosTuner");
}
