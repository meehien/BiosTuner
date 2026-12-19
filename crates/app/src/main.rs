#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! BiosTuner desktop app (Windows only): the core behind a frameless Tauri window. Runs elevated (its manifest
//! asks for it) as writing the BIOS's settings needs the firmware privilege of an administrator.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager, State};

use biostuner_core::apply::{self, Change};
use biostuner_core::catalog::Catalog;
use biostuner_core::nvram::Nvram;
use biostuner_core::state::State as Stores;
use biostuner_core::{cmo, firmware, live, paths, profile, snapshot, sys, wmi};

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct Settings {
    window: Option<(i32, i32, u32, u32, bool)>,
    changes_hidden: bool,
}

struct AppState {
    cat: Catalog,
    data: Result<PathBuf, String>,
    nv: Result<Box<dyn Nvram>, String>,
    settings: Mutex<Settings>,
    /// The latest CPU readings (Windows' counters, one sample a second, see live.rs).
    live: std::sync::Arc<Mutex<live::Live>>,
    /// What the clean-up after a BIOS update restart did at this start (see firmware::clean_up).
    cleanup: Mutex<Option<Result<firmware::Cleanup, String>>>,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn data(st: &AppState) -> Result<PathBuf, String> {
    st.data.clone()
}

fn sub(st: &AppState, name: &str) -> Result<PathBuf, String> {
    let d = data(st)?.join(name);
    std::fs::create_dir_all(&d).map_err(err)?;
    Ok(d)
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
    changes_hidden: bool,
}

#[tauri::command]
fn info(st: State<'_, AppState>) -> Info {
    let system = sys::system();
    let unreadable = match nv(&st) {
        Ok(n) => Stores::read(&st.cat, n).missing.into_iter().filter(|(_, why)| why != "not present").map(|(k, v)| format!("{k}: {v}")).collect(),
        Err(_) => vec![],
    };
    Info {
        bios_matches: system.bios == st.cat.bios,
        catalogue_bios: st.cat.bios.clone(),
        catalogue_board: st.cat.board.clone(),
        system,
        data_dir: data(&st).map(|d| d.display().to_string()).unwrap_or_else(|e| e),
        nvram_error: st.nv.as_ref().err().cloned(),
        unreadable,
        catalogues: Catalog::versions(),
        changes_hidden: st.settings.lock().unwrap().changes_hidden,
    }
}

/// The whole catalogue of the installed BIOS (JSON text; parsed once by the UI).
#[tauri::command]
fn catalog(st: State<'_, AppState>) -> &'static str {
    Catalog::json_for(&st.cat.bios).unwrap_or(biostuner_core::catalog::BUILTIN[0].1)
}

#[tauri::command]
fn values(st: State<'_, AppState>) -> Result<biostuner_core::state::Values, String> {
    Stores::read(&st.cat, nv(&st)?).values(&st.cat).map_err(err)
}

#[tauri::command]
fn apply_changes(st: State<'_, AppState>, changes: Vec<Change>) -> Result<apply::Report, String> {
    let bios = sys::system().bios;
    apply::apply(&st.cat, nv(&st)?, &wmi::AsusWmi, &bios, &changes, &sub(&st, "snapshots")?).map_err(|e| format!("{e:#}"))
}

/// The latest CPU readings; the page also gets each new sample as the "live" event.
#[tauri::command]
fn live_now(st: State<'_, AppState>) -> live::Live {
    st.live.lock().unwrap().clone()
}

#[tauri::command]
fn snapshots(st: State<'_, AppState>) -> Result<Vec<snapshot::Manifest>, String> {
    Ok(snapshot::list(&sub(&st, "snapshots")?))
}

#[tauri::command]
fn snapshot_take(st: State<'_, AppState>, reason: String) -> Result<String, String> {
    let s = Stores::read(&st.cat, nv(&st)?);
    snapshot::take(&st.cat, &s, &sub(&st, "snapshots")?, &reason).map_err(err)
}

/// The changes that bring the writable settings back to a snapshot.
#[tauri::command]
fn snapshot_changes(st: State<'_, AppState>, name: String) -> Result<Vec<Change>, String> {
    let now = Stores::read(&st.cat, nv(&st)?);
    let then = snapshot::load(&st.cat, &sub(&st, "snapshots")?, &name).map_err(err)?;
    Ok(apply::changes_to(&st.cat, &now, &then))
}

/// Every setting that differs between a snapshot and now: (id, then, now).
#[tauri::command]
fn snapshot_diff(st: State<'_, AppState>, name: String) -> Result<Vec<(String, Option<u64>, Option<u64>)>, String> {
    let now = Stores::read(&st.cat, nv(&st)?);
    let then = snapshot::load(&st.cat, &sub(&st, "snapshots")?, &name).map_err(err)?;
    Ok(st.cat.items.iter().filter_map(|i| {
        let (a, b) = (then.value(i), now.value(i));
        (a != b).then(|| (i.id.clone(), a, b))
    }).collect())
}

#[tauri::command]
fn snapshot_delete(st: State<'_, AppState>, name: String) -> Result<(), String> {
    snapshot::delete(&sub(&st, "snapshots")?, &name).map_err(err)
}

#[tauri::command]
fn profiles(st: State<'_, AppState>) -> Result<Vec<profile::Profile>, String> {
    Ok(profile::list(&sub(&st, "profiles")?))
}

/// Saves the current writable settings, with `changes` (the pending ones) on top, as a profile.
#[tauri::command]
fn profile_save(st: State<'_, AppState>, name: String, note: String, changes: Vec<Change>) -> Result<(), String> {
    let s = Stores::read(&st.cat, nv(&st)?);
    let p = profile::capture(&st.cat, &s, &changes, &name, &note);
    profile::save(&sub(&st, "profiles")?, &p).map_err(err)
}

#[tauri::command]
fn profile_changes(st: State<'_, AppState>, name: String) -> Result<Vec<Change>, String> {
    let p = profile::list(&sub(&st, "profiles")?).into_iter().find(|p| p.name == name).ok_or("no such profile")?;
    let s = Stores::read(&st.cat, nv(&st)?);
    Ok(profile::changes(&st.cat, &s, &p).0)
}

#[derive(Serialize)]
struct CmoPlan {
    file: String,
    board: String,
    board_matches: bool,
    plan: cmo::Plan,
}

/// Opens an ASUS .CMO profile (the BIOS's "Save to USB"): the changes for the settings Windows can write, the
/// Ai Tweaker values translated into AMD Overclocking, and what differs in the locked stores.
#[tauri::command]
fn cmo_open(st: State<'_, AppState>, path: String) -> Result<CmoPlan, String> {
    let raw = std::fs::read(&path).map_err(err)?;
    let c = cmo::parse(&raw).map_err(|e| format!("{e:#}"))?;
    let now = Stores::read(&st.cat, nv(&st)?);
    let target = c.state(&st.cat);
    let board = sys::system().board;
    Ok(CmoPlan {
        file: PathBuf::from(&path).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or(path.clone()),
        board_matches: c.board.eq_ignore_ascii_case(&firmware::model_of(&board)),
        board: c.board,
        plan: cmo::plan(&st.cat, &now, &target),
    })
}

/// Saves a .CMO's writable settings (with the translated Ai Tweaker values) as a BiosTuner profile.
#[tauri::command]
fn cmo_to_profile(st: State<'_, AppState>, path: String, name: String) -> Result<(), String> {
    let raw = std::fs::read(&path).map_err(err)?;
    let c = cmo::parse(&raw).map_err(|e| format!("{e:#}"))?;
    let now = Stores::read(&st.cat, nv(&st)?);
    let plan = cmo::plan(&st.cat, &now, &c.state(&st.cat));
    let p = profile::capture(&st.cat, &now, &plan.changes, &name, &format!("from {}", PathBuf::from(&path).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()));
    profile::save(&sub(&st, "profiles")?, &p).map_err(err)
}

// ---- BIOS updates

#[tauri::command]
async fn fw_releases(app: tauri::AppHandle) -> Result<Vec<firmware::Release>, String> {
    let board = sys::system().board;
    let _ = app;
    tauri::async_runtime::spawn_blocking(move || firmware::releases(&board).map_err(|e| format!("{e:#}"))).await.map_err(err)?
}

fn fw_dir(st: &AppState) -> Result<PathBuf, String> {
    sub(st, "firmware")
}

/// Downloads a version from ASUS and checks it (SHA-256, capsule, board). Progress as "fw-progress" events.
#[tauri::command]
async fn fw_download(app: tauri::AppHandle, release: firmware::Release) -> Result<firmware::Checked, String> {
    let dir = fw_dir(&app.state::<AppState>())?;
    let board = sys::system().board;
    let h = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        firmware::download(&release, &board, &dir, &|done, total| {
            let _ = h.emit("fw-progress", (done, total));
        })
        .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(err)?
}

/// Copies a checked capsule to the EFI system partition and marks it for the next restart. Takes a snapshot and
/// saves the current settings as a profile first (a BIOS update sets the settings back to their defaults).
#[tauri::command]
fn fw_stage(st: State<'_, AppState>, checked: firmware::Checked) -> Result<firmware::Staged, String> {
    let n = nv(&st)?;
    // Check the file again: it is what gets flashed. It must be the one the download extracted, unchanged.
    let fw_dir = sub(&st, "firmware")?;
    let path = PathBuf::from(&checked.path);
    if !path.canonicalize().map(|p| fw_dir.canonicalize().is_ok_and(|d| p.starts_with(d))).unwrap_or(false) {
        return Err("the capsule is not one BiosTuner downloaded".into());
    }
    let cap = std::fs::read(&path).map_err(err)?;
    let again = firmware::check_capsule(&cap, &sys::system().board);
    if !(again.capsule_ok && again.board_matches && checked.sha256_matches && firmware::sha256_hex(&cap) == checked.cap_sha256) {
        let mut why = again.notes.clone();
        if firmware::sha256_hex(&cap) != checked.cap_sha256 {
            why.push("the file changed since it was checked".into());
        }
        return Err(format!("the capsule did not pass the checks: {}", why.join("; ")));
    }
    let s = Stores::read(&st.cat, n);
    snapshot::take(&st.cat, &s, &sub(&st, "snapshots")?, &format!("before the BIOS update to {}", checked.version)).map_err(err)?;
    let p = profile::capture(&st.cat, &s, &[], &format!("Before BIOS {}", checked.version), &format!("saved on BIOS {} before the update", st.cat.bios));
    profile::save(&sub(&st, "profiles")?, &p).map_err(err)?;
    // The update changes the TPM measurements: without a suspension BitLocker asks for the recovery key.
    match sys::bitlocker_on() {
        Some(true) => sys::suspend_bitlocker_one_restart().map_err(|e| format!("BitLocker could not be suspended, so nothing was staged: {e:#}"))?,
        Some(false) => {}
        None => return Err("BitLocker's state could not be read, so nothing was staged".into()),
    }
    firmware::stage(n, &checked, &fw_dir).map_err(|e| format!("{e:#}"))
}

#[derive(Serialize)]
struct FwStatus {
    installed: String,
    staged: Option<firmware::Staged>,
    staged_error: Option<String>,
    last: Option<firmware::CapsuleResult>,
    bitlocker: String,
    /// What the clean-up after a BIOS update restart did when the app started.
    cleanup: Option<firmware::Cleanup>,
    cleanup_error: Option<String>,
}

#[tauri::command]
fn fw_status(st: State<'_, AppState>) -> Result<FwStatus, String> {
    let n = nv(&st)?;
    let (staged, staged_error) = match sub(&st, "firmware").and_then(|d| firmware::staged(n, &d).map_err(|e| format!("{e:#}"))) {
        Ok(s) => (Some(s), None),
        Err(e) => (None, Some(format!("{e:#}"))),
    };
    let bitlocker = match sys::bitlocker_on() {
        Some(true) => "on: suspended for the update's restart, then it resumes by itself",
        Some(false) => "off or suspended",
        None => "state unknown",
    };
    let (cleanup, cleanup_error) = match st.cleanup.lock().unwrap().clone() {
        Some(Ok(c)) => (Some(c), None),
        Some(Err(e)) => (None, Some(e)),
        None => (None, None),
    };
    Ok(FwStatus { installed: sys::system().bios, staged, staged_error, last: firmware::last_result(n).ok().flatten(), bitlocker: bitlocker.into(), cleanup, cleanup_error })
}

#[tauri::command]
fn fw_cancel(st: State<'_, AppState>) -> Result<firmware::Staged, String> {
    firmware::cancel(nv(&st)?, &sub(&st, "firmware")?).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
fn set_changes_hidden(st: State<'_, AppState>, hidden: bool) {
    st.settings.lock().unwrap().changes_hidden = hidden;
    save_settings(&st);
}

#[tauri::command]
fn profile_delete(st: State<'_, AppState>, name: String) -> Result<(), String> {
    profile::delete(&sub(&st, "profiles")?, &name).map_err(err)
}

#[tauri::command]
fn restart(firmware: bool) -> Result<(), String> {
    sys::restart(firmware).map_err(err)
}

#[tauri::command]
fn open_folder(st: State<'_, AppState>, name: String) -> Result<(), String> {
    let d = if name.is_empty() { data(&st)? } else { sub(&st, &name)? };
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

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState { cat: Catalog::for_bios(&sys::system().bios), data: data.clone(), nv, settings: Mutex::new(settings), live: Default::default(), cleanup: Mutex::new(None) })
        .setup(move |app| {
            // After a restart: remove what a staged BIOS update left (only when BiosTuner staged one and the firmware
            // took the request), off the UI thread because it mounts the EFI system partitions.
            {
                use tauri::Manager;
                let h = app.handle().clone();
                std::thread::spawn(move || {
                    let st = h.state::<AppState>();
                    let (Ok(n), Ok(dir)) = (crate::nv(&st), sub(&st, "firmware")) else { return };
                    match firmware::clean_up(n, &dir, &sys::system().bios) {
                        Ok(Some(c)) => *st.cleanup.lock().unwrap() = Some(Ok(c)),
                        Ok(None) => {}
                        Err(e) => *st.cleanup.lock().unwrap() = Some(Err(format!("{e:#}"))),
                    }
                });
            }
            // CPU readings: Windows collects the counters once a second and signals; each sample goes to the page.
            {
                use tauri::{Emitter, Manager};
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
                .min_inner_size(1080.0, 680.0);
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
            values,
            apply_changes,
            live_now,
            snapshots,
            snapshot_take,
            snapshot_changes,
            snapshot_diff,
            snapshot_delete,
            profiles,
            profile_save,
            profile_changes,
            profile_delete,
            cmo_open,
            cmo_to_profile,
            fw_releases,
            fw_download,
            fw_stage,
            fw_status,
            fw_cancel,
            set_changes_hidden,
            restart,
            open_folder,
        ])
        .run(tauri::generate_context!())
        .expect("BiosTuner");
}
