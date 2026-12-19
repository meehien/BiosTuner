#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! BiosTuner desktop app (Windows only): the core behind a frameless Tauri window. Runs elevated (its manifest
//! asks for it) as writing the BIOS's settings needs the firmware privilege of an administrator.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{Manager, State};

use biostuner_core::apply::{self, Change};
use biostuner_core::catalog::Catalog;
use biostuner_core::nvram::Nvram;
use biostuner_core::state::State as Stores;
use biostuner_core::{live, paths, profile, snapshot, sys, wmi};

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Settings {
    smu_cli: Option<String>,
    window: Option<(i32, i32, u32, u32, bool)>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { smu_cli: Some(r"D:\Tools\CoreCycler\tools\ryzen-smu-cli\ryzen-smu-cli.exe".into()), window: None }
    }
}

struct AppState {
    cat: Catalog,
    data: Result<PathBuf, String>,
    nv: Result<Box<dyn Nvram>, String>,
    settings: Mutex<Settings>,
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
    smu_cli: Option<String>,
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
        smu_cli: st.settings.lock().unwrap().smu_cli.clone(),
    }
}

/// The whole catalogue (JSON text; parsed once by the UI).
#[tauri::command]
fn catalog() -> &'static str {
    biostuner_core::catalog::BUILTIN_1805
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

#[tauri::command]
fn live_now(st: State<'_, AppState>) -> live::Live {
    let smu = st.settings.lock().unwrap().smu_cli.clone().map(PathBuf::from);
    live::read(smu.as_deref())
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
    let mut p = profile::capture(&st.cat, &s, &name, &note);
    for c in changes {
        if let Some(it) = st.cat.item(&c.id) {
            // The profile keeps one item per field: replace whichever item of this field it holds.
            let same: Vec<String> = p.values.keys().filter(|k| st.cat.item(k).is_some_and(|o| o.store == it.store && o.offset == it.offset)).cloned().collect();
            for k in same {
                p.values.remove(&k);
            }
            p.values.insert(c.id, c.value);
        }
    }
    profile::save(&sub(&st, "profiles")?, &p).map_err(err)
}

#[tauri::command]
fn profile_changes(st: State<'_, AppState>, name: String) -> Result<Vec<Change>, String> {
    let p = profile::list(&sub(&st, "profiles")?).into_iter().find(|p| p.name == name).ok_or("no such profile")?;
    let s = Stores::read(&st.cat, nv(&st)?);
    Ok(profile::changes(&st.cat, &s, &p))
}

#[tauri::command]
fn profile_delete(st: State<'_, AppState>, name: String) -> Result<(), String> {
    profile::delete(&sub(&st, "profiles")?, &name).map_err(err)
}

#[tauri::command]
fn set_smu_cli(st: State<'_, AppState>, path: Option<String>) {
    st.settings.lock().unwrap().smu_cli = path.filter(|p| !p.trim().is_empty());
    save_settings(&st);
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
        .manage(AppState { cat: Catalog::builtin(), data: data.clone(), nv, settings: Mutex::new(settings) })
        .setup(move |app| {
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
            set_smu_cli,
            restart,
            open_folder,
        ])
        .run(tauri::generate_context!())
        .expect("BiosTuner");
}
