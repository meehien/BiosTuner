//! What the window shows and what its controls do: the state of App.svelte, Setting.svelte, CoreGrid.svelte and
//! Firmware.svelte (tag v0.8.4) in Rust. Every event changes the state and calls `render`, which fills the Slint
//! models; Slint only draws.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use biostuner_core::{advice, classify};
use biostuner_core::catalog::{Available, Catalog, Item};
use biostuner_core::cmo::Edit;
use biostuner_core::cond::{Visibility, item_visibility, visibility};
use biostuner_core::drives::Drive;
use biostuner_core::firmware::{Checked, Release};
use biostuner_core::live::Live;
use biostuner_core::snapshot::Manifest;
use biostuner_core::state::Values;

use crate::api::*;
use crate::fmt::*;
use crate::layout::{self, Layout};
use crate::{
    AppWindow, Bar, CardData, Change, CheckRow, ChipData, CoreData, Crumb, DiffRow, FileRow, FootSeg, FwData, KV, NavRow,
    NoticeData, ProfileRow, ReleaseRow, SettingData, Slot, SnapRow, SubForm, TwoCol,
};

// ---------------------------------------------------------------------------------------------------- state

/// A pending change: a number for choices and numbers, a text for ASUS text fields.
#[derive(Clone, Debug, PartialEq)]
pub enum PV {
    N(u64),
    T(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum View {
    Overview,
    Form(String),
    Firmware,
    Profiles,
    Snapshots,
    Settings,
}

#[derive(Clone, Debug)]
pub enum SeedCmd {
    Bios,
    Cmo(String),
    Snapshot(String),
}

#[derive(Clone, Debug)]
pub enum Dialog {
    Save { name: String, replace: bool },
    Seed,
    Discard(SeedCmd),
    Restart(bool),
    AddCard,
    CatImported(Imported),
    DelSnap(String),
    FwPut(Checked),
    /// What a snapshot of another BIOS version carried over (the report is in the seed).
    Carried,
    /// The changes of a profile BiosTuner wrote that the BIOS does not hold (the path of the profile).
    ProfileCheck(String),
    Error { title: String, text: String },
}

#[derive(Clone, Copy, Debug, Default)]
struct Peak {
    w: f64,
    mhz: f64,
}

/// A card held with the pointer: where it was grabbed and where it is now (grid coordinates).
#[derive(Clone, Debug)]
struct Drag {
    id: String,
    x0: f32,
    y0: f32,
    dx: f32,
    dy: f32,
    active: bool,
    ghost: (f32, f32),
    drop: Option<(usize, usize)>,
}

#[derive(Default)]
struct Fw {
    releases: Option<Vec<Release>>,
    list_error: String,
    status: Option<Result<FwStatus, String>>,
    busy: String,
    progress: Option<(u64, u64)>,
    checked: Option<Checked>,
    show_all: bool,
    put_path: String,
    desc_open: HashSet<String>,
}

/// Indexes of the catalogue.
#[derive(Default)]
struct Index {
    by_id: HashMap<String, usize>,
    forms: HashMap<String, usize>,
    kids: HashMap<String, Vec<String>>,
    items_of: HashMap<String, Vec<usize>>,
    by_field: HashMap<String, usize>,
}

/// Recomputed at each render: what the current values hide, and per page the counts the tree shows.
#[derive(Default)]
struct Derived {
    vis: Vec<Visibility>,
    form_hidden: HashMap<String, bool>,
}

/// The models of the window, made once and updated in place.
struct Models {
    nav: Rc<VecModel<NavRow>>,
    settings: Rc<VecModel<SettingData>>,
    cards: Rc<VecModel<CardData>>,
    slots: Rc<VecModel<Slot>>,
    crumbs: Rc<VecModel<Crumb>>,
    subforms: Rc<VecModel<SubForm>>,
    cores: Rc<VecModel<CoreData>>,
    changes: Rc<VecModel<Change>>,
    profiles: Rc<VecModel<ProfileRow>>,
    snaps: Rc<VecModel<SnapRow>>,
    drives: Rc<VecModel<SharedString>>,
}

const ROOTS: &[&str] = &["aod/0x100", "setup/0x2715", "setup/0x2718", "setup/0x2716", "setup/0x2719", "setup/0x2714", "cbs/0x7000", "pbs/0xB"];

/// The tree: (section title, [(key, label, icon)]); a key is "overview", "firmware", ... or "form:<id>".
fn nav_sections() -> Vec<(&'static str, Vec<(&'static str, &'static str, &'static str)>)> {
    vec![
        ("", vec![("overview", "Overview", ICON_OVERVIEW)]),
        (
            "BIOS SETUP",
            vec![
                ("form:setup/0x2714", "Ai Tweaker", ICON_SLIDERS),
                ("form:aod/0x100", "AMD Overclocking", ICON_CHIP),
                ("form:setup/0x2715", "Advanced", ICON_ADVANCED),
                ("form:cbs/0x7000", "AMD CBS", ICON_LAYERS),
                ("form:pbs/0xB", "AMD PBS", ICON_LAYERS),
                ("form:setup/0x2718", "Boot", ICON_BOOT),
                ("form:setup/0x2716", "Monitor", ICON_MONITOR),
                ("form:setup/0x2719", "Tool", ICON_TOOL),
            ],
        ),
        ("MANAGE", vec![("firmware", "BIOS update", ICON_DOWNLOAD), ("profiles", "Profiles", ICON_BOOKMARK), ("snapshots", "Snapshots", ICON_HISTORY), ("settings", "Settings", ICON_GEAR)]),
    ]
}

// The icons the program picks itself (the cards and the tree); the same paths as ui/icons.slint.
const ICON_OVERVIEW: &str = "M2.0 2.0h5.0v5.0h-5.0z M9.0 2.0h5.0v5.0h-5.0z M2.0 9.0h5.0v5.0h-5.0z M9.0 9.0h5.0v5.0h-5.0z";
const ICON_CHIP: &str = "M4.0 4.0h8.0v8.0h-8.0z M6 1.5V4M8 1.5V4M10 1.5V4M6 12v2.5M8 12v2.5M10 12v2.5M1.5 6H4M1.5 8H4M1.5 10H4M12 6h2.5M12 8h2.5M12 10h2.5";
const ICON_BOLT: &str = "M9 1.5 3.5 9H8l-1 5.5L12.5 7H8z";
const ICON_MEMORY: &str = "M1.5 4.5h13.0v6.0h-13.0z M4 10.5v2M6.5 10.5v2M9 10.5v2M11.5 10.5v2M4 7h1.5M7 7h1.5M10 7h1.5";
const ICON_SLIDERS: &str = "M2 4h12M2 8h12M2 12h12 M8.4 4.0a1.6 1.6 0 1 0 3.2 0a1.6 1.6 0 1 0 -3.2 0z M3.9 8.0a1.6 1.6 0 1 0 3.2 0a1.6 1.6 0 1 0 -3.2 0z M7.4 12.0a1.6 1.6 0 1 0 3.2 0a1.6 1.6 0 1 0 -3.2 0z";
const ICON_ADVANCED: &str = "M2.5 4h7M12 4h1.5M2.5 12h2M7 12h6.5 M9.0 4.0a1.5 1.5 0 1 0 3.0 0a1.5 1.5 0 1 0 -3.0 0z M4.0 12.0a1.5 1.5 0 1 0 3.0 0a1.5 1.5 0 1 0 -3.0 0z M2.5 8h11";
const ICON_MONITOR: &str = "M1 8.5h3l2-5 3 9 2-4h4";
const ICON_BOOT: &str = "M8 1.8v5.4 M4.6 3.6a5.5 5.5 0 1 0 6.8 0";
const ICON_TOOL: &str = "M10.5 1.8a3.3 3.3 0 0 0-3.2 4.3l-5.2 5.2a1.4 1.4 0 0 0 2 2l5.2-5.2a3.3 3.3 0 0 0 4.3-3.2l-2 1.2-1.7-1-.1-2z";
const ICON_LAYERS: &str = "M8 2 1.8 5.2 8 8.4l6.2-3.2z M1.8 8 8 11.2 14.2 8M1.8 10.8 8 14l6.2-3.2";
const ICON_BOOKMARK: &str = "M4 2h8v12l-4-3-4 3z";
const ICON_HISTORY: &str = "M2.5 8a5.5 5.5 0 1 0 1.6-3.9 M2 2v3h3 M8 5v3.2l2.2 1.4";
const ICON_GEAR: &str = "M8.00 2.60 L9.40 0.94 L10.76 1.35 L11.00 3.51 L11.82 4.18 L13.99 4.00 L14.65 5.24 L13.30 6.95 L13.40 8.00 L15.06 9.40 L14.65 10.76 L12.49 11.00 L11.82 11.82 L12.00 13.99 L10.76 14.65 L9.05 13.30 L8.00 13.40 L6.60 15.06 L5.24 14.65 L5.00 12.49 L4.18 11.82 L2.01 12.00 L1.35 10.76 L2.70 9.05 L2.60 8.00 L0.94 6.60 L1.35 5.24 L3.51 5.00 L4.18 4.18 L4.00 2.01 L5.24 1.35 L6.95 2.70Z M5.7 8.0a2.3 2.3 0 1 0 4.6 0a2.3 2.3 0 1 0 -4.6 0z";
const ICON_DOWNLOAD: &str = "M8 2v8M4.5 6.5 8 10l3.5-3.5M2.5 13.5h11";
const ICON_PINNED: &str = "M6 2h4l-.6 4.2L12 8.5H4l2.6-2.3z M8 8.5V14";
const ICON_RESTART: &str = "M13 8a5 5 0 1 1-1.5-3.6 M12 1.5v3h-3";

/// One line under each top menu's title: what the menu is for.
fn root_note(fid: &str) -> &'static str {
    match fid {
        "setup/0x2714" => "ASUS's overclocking menu: CPU and memory ratios, EXPO, DRAM timings, voltages, DIGI+ VRM and power.",
        "aod/0x100" => "AMD's overclocking menu: PBO, Curve Optimizer, memory and Infinity Fabric. An active value here overrides the matching Ai Tweaker or AMD CBS setting.",
        "setup/0x2715" => "Platform settings: CPU features, onboard devices, PCIe, storage, USB, network and power management.",
        "cbs/0x7000" => "AMD's low-level settings for the CPU, memory controller, Infinity Fabric and I/O. Mostly left on Auto.",
        "pbs/0xB" => "AMD's platform settings for PCIe lanes, clocks and onboard controllers.",
        "setup/0x2718" => "Boot order, fast boot, CSM, Secure Boot and start-up behaviour.",
        "setup/0x2716" => "Temperatures, voltages and fan control (Q-Fan).",
        "setup/0x2719" => "ASUS's tools: EZ Flash, user profiles and SPD information.",
        _ => "",
    }
}

/// The overview's own cards (pinned pages are "form:<id>").
const CARDS: &[(&str, &str)] = &[("bios", "BIOS"), ("cpu", "CPU"), ("pbo", "PBO"), ("co", "Curve Optimizer"), ("memory", "Memory"), ("snapshots", "Snapshots"), ("profiles", "Profiles")];

/// Rated maximum boost clock (AMD's specification, MHz) of the Ryzen 9000 desktop CPUs, for the PBO footer.
const RATED_BOOST: &[(&str, u64)] = &[("9950X3D", 5700), ("9950X", 5700), ("9900X3D", 5500), ("9900X", 5600), ("9800X3D", 5200), ("9700X", 5500), ("9600X", 5400), ("9600", 5200)];

// Sizes of a card (size B), the same numbers as ui/card.slint.
const PAD_T: f32 = 9.0;
const TITLE_H: f32 = 18.0;
const BLOCK: f32 = 8.0;
const LBL_H: f32 = 15.0;
const BIG_H: f32 = 24.0;
const ROW_H: f32 = 15.0;
const ROW_GAP: f32 = 2.0;
const FOOT_H: f32 = 28.0;
const GAP: f32 = 12.0;

pub struct App {
    pub api: Arc<dyn Api>,
    ui: slint::Weak<AppWindow>,
    /// Work runs on threads and comes back through the event loop; in `sync` mode (the tests) it runs at once.
    pub sync: bool,
    m: Models,
    cat: Option<Catalog>,
    idx: Index,
    d: Derived,
    info: Info,
    values: Values,
    live: Option<Live>,
    load_error: String,
    pending: Vec<(String, PV)>,
    view: View,
    query: String,
    show_hidden: bool,
    filter: i32,
    expanded: HashSet<String>,
    busy: String,
    saved: Option<Written>,
    dialog: Option<Dialog>,
    snaps: Option<Vec<Manifest>>,
    profiles: Option<Vec<ProfileFile>>,
    snap_diff: BTreeMap<String, Diff>,
    seed: Option<SeedInfo>,
    text_editable: HashSet<String>,
    drives: Option<Vec<Drive>>,
    drive_values: Vec<Option<String>>,
    changes_hidden: bool,
    guide_hidden: bool,
    cards: Vec<String>,
    layouts: BTreeMap<String, Layout>,
    drag: Option<Drag>,
    catalogs: Option<Vec<Available>>,
    profiles_reading: bool,
    ready: bool,
    asus_newest: Option<Option<Release>>,
    peak: Option<Peak>,
    last_diff: Option<(String, usize)>,
    errors: HashMap<String, String>,
    help_open: HashSet<String>,
    core_errors: HashMap<usize, String>,
    /// The option values behind the choices shown in each setting's list (index -> value).
    choice_values: HashMap<String, Vec<u64>>,
    /// The list rows the profiles card shows (index -> .CMO path).
    profile_rows: Vec<String>,
    fw: Fw,
    grid_w: f32,
    cols: usize,
    row_h: f32,
    scroll_token: i32,
    /// The pages opened, oldest first, and where in it the window is (back and forward move here).
    history: Vec<View>,
    at: usize,
    pub now: fn() -> u64,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static LATER: RefCell<Vec<Box<dyn FnOnce(&mut App)>>> = const { RefCell::new(Vec::new()) };
}

/// Runs `f` on the app and renders. A call that comes while the app is in use (a callback raised by the render
/// itself) runs after it.
pub fn with_app(f: impl FnOnce(&mut App) + 'static) {
    let mut f = Some(f);
    APP.with(|a| {
        if let Ok(mut a) = a.try_borrow_mut() {
            if let Some(app) = a.as_mut()
                && let Some(f) = f.take()
            {
                f(app);
                app.flush_later();
                app.render();
            }
        }
    });
    if let Some(f) = f {
        LATER.with(|l| l.borrow_mut().push(Box::new(f)));
    }
}

/// Reads the app (for the tests).
pub fn read_app<T>(f: impl FnOnce(&App) -> T) -> T {
    APP.with(|a| f(a.borrow().as_ref().expect("app")))
}

pub fn install(app: App) {
    APP.with(|a| *a.borrow_mut() = Some(app));
}

fn sv(s: impl AsRef<str>) -> SharedString {
    SharedString::from(s.as_ref())
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

/// Puts `new` into `m`, changing only the rows that differ when the length is the same (so the rows keep their
/// state: a field being edited, an open list).
fn sync<T: Clone + PartialEq + 'static>(m: &VecModel<T>, new: Vec<T>) {
    if m.row_count() == new.len() {
        for (k, v) in new.into_iter().enumerate() {
            if m.row_data(k).as_ref() != Some(&v) {
                m.set_row_data(k, v);
            }
        }
    } else {
        m.set_vec(new);
    }
}

fn cap1(t: &str) -> String {
    let mut c = t.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn norm(t: &str) -> String {
    t.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

impl App {
    pub fn new(api: Arc<dyn Api>, ui: &AppWindow) -> App {
        let m = Models {
            nav: Rc::new(VecModel::default()),
            settings: Rc::new(VecModel::default()),
            cards: Rc::new(VecModel::default()),
            slots: Rc::new(VecModel::default()),
            crumbs: Rc::new(VecModel::default()),
            subforms: Rc::new(VecModel::default()),
            cores: Rc::new(VecModel::default()),
            changes: Rc::new(VecModel::default()),
            profiles: Rc::new(VecModel::default()),
            snaps: Rc::new(VecModel::default()),
            drives: Rc::new(VecModel::default()),
        };
        ui.set_nav(ModelRc::from(m.nav.clone()));
        ui.set_settings(ModelRc::from(m.settings.clone()));
        ui.set_cards(ModelRc::from(m.cards.clone()));
        ui.set_slots(ModelRc::from(m.slots.clone()));
        ui.set_crumbs(ModelRc::from(m.crumbs.clone()));
        ui.set_subforms(ModelRc::from(m.subforms.clone()));
        ui.set_cores(ModelRc::from(m.cores.clone()));
        ui.set_changes(ModelRc::from(m.changes.clone()));
        ui.set_profiles(ModelRc::from(m.profiles.clone()));
        ui.set_snaps(ModelRc::from(m.snaps.clone()));
        ui.set_drive_options(ModelRc::from(m.drives.clone()));
        App {
            api,
            ui: ui.as_weak(),
            sync: false,
            m,
            cat: None,
            idx: Index::default(),
            d: Derived::default(),
            info: Info::default(),
            values: Values::default(),
            live: None,
            load_error: String::new(),
            pending: vec![],
            view: View::Overview,
            query: String::new(),
            show_hidden: false,
            filter: 0,
            // Every menu starts closed; opening a page opens the menus above it.
            expanded: HashSet::new(),
            busy: String::new(),
            saved: None,
            dialog: None,
            snaps: None,
            profiles: None,
            snap_diff: BTreeMap::new(),
            seed: None,
            text_editable: HashSet::new(),
            drives: None,
            drive_values: vec![],
            changes_hidden: false,
            guide_hidden: false,
            cards: CARDS.iter().map(|c| c.0.to_string()).collect(),
            layouts: BTreeMap::new(),
            drag: None,
            catalogs: None,
            profiles_reading: false,
            ready: false,
            asus_newest: None,
            peak: None,
            last_diff: None,
            errors: HashMap::new(),
            help_open: HashSet::new(),
            core_errors: HashMap::new(),
            choice_values: HashMap::new(),
            profile_rows: vec![],
            fw: Fw::default(),
            grid_w: 0.0,
            cols: 3,
            row_h: 0.0,
            scroll_token: 0,
            history: vec![View::Overview],
            at: 0,
            now: crate::fmt::now,
        }
    }

    fn ui(&self) -> Option<AppWindow> {
        self.ui.upgrade()
    }

    fn flush_later(&mut self) {
        loop {
            let jobs: Vec<_> = LATER.with(|l| l.borrow_mut().drain(..).collect());
            if jobs.is_empty() {
                break;
            }
            for j in jobs {
                j(self);
            }
        }
    }

    /// Runs `job` away from the window and gives its result to `done` on the window's thread.
    fn bg<T: Send + 'static>(&mut self, job: impl FnOnce(&dyn Api) -> T + Send + 'static, done: impl FnOnce(&mut App, T) + Send + 'static) {
        let api = self.api.clone();
        if self.sync {
            let t = job(api.as_ref());
            LATER.with(|l| l.borrow_mut().push(Box::new(move |a: &mut App| done(a, t))));
            return;
        }
        std::thread::spawn(move || {
            let t = job(api.as_ref());
            let _ = slint::invoke_from_event_loop(move || with_app(move |a| done(a, t)));
        });
    }

    // ------------------------------------------------------------------------------------------------ loading

    /// Reads everything the window needs, then the snapshots and profiles, ASUS's list and the CPU readings.
    pub fn start(&mut self) {
        self.bg(
            |api| {
                let info = api.info();
                let cat = api.catalog();
                let values = api.values();
                (info, cat, values)
            },
            |a, (info, cat, values)| {
                a.set_info(info);
                a.set_catalog(cat);
                match values {
                    Ok(v) => a.apply_seed(v),
                    Err(e) => a.load_error = e,
                }
                a.bg(
                    |api| (api.snapshots(), api.profiles()),
                    |a, (s, p)| {
                        match s {
                            Ok(s) => a.snaps = Some(s),
                            Err(e) => a.error("", &e),
                        }
                        match p {
                            Ok(p) => a.profiles = Some(p),
                            Err(e) => a.error("", &e),
                        }
                        a.ready = true;
                        a.load_last_diff();
                    },
                );
            },
        );
        self.bg(
            |api| api.fw_releases(),
            |a, r| {
                let v = |x: &Release| x.version.parse::<f64>().unwrap_or(0.0);
                a.asus_newest = Some(match r {
                    Ok(r) => r.into_iter().reduce(|x, y| if v(&y) > v(&x) { y } else { x }),
                    Err(_) => None,
                });
            },
        );
        let sync = self.sync;
        let api = self.api.clone();
        if sync {
            let samples = Rc::new(RefCell::new(vec![]));
            let s2 = samples.clone();
            // The mock gives one sample at once; keep it for after this call.
            let store = std::sync::Mutex::new(vec![]);
            let store = Arc::new(store);
            let st2 = store.clone();
            api.start_live(Box::new(move |l| st2.lock().unwrap().push(l)));
            for l in store.lock().unwrap().drain(..) {
                s2.borrow_mut().push(l);
            }
            for l in samples.borrow_mut().drain(..) {
                self.on_live(l);
            }
        } else {
            api.start_live(Box::new(|l| {
                let _ = slint::invoke_from_event_loop(move || with_app(move |a| a.on_live(l)));
            }));
        }
    }

    pub fn set_info(&mut self, info: Info) {
        self.changes_hidden = info.changes_hidden;
        self.guide_hidden = info.guide_hidden;
        // Stored overview: { cards, layouts }; an older list of card ids becomes the cards in reading order.
        match &info.overview {
            Some(serde_json::Value::Array(a)) => {
                self.cards = a.iter().filter_map(|v| v.as_str().map(String::from)).collect();
                self.layouts.clear();
            }
            Some(o) if o.get("cards").is_some() => {
                self.cards = o["cards"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
                self.layouts.clear();
                for (n, l) in o.get("layouts").and_then(|l| l.as_object()).into_iter().flatten() {
                    let mut lay = Layout::new();
                    for (id, p) in l.as_object().into_iter().flatten() {
                        if let (Some(r), Some(c)) = (p.get(0).and_then(|v| v.as_u64()), p.get(1).and_then(|v| v.as_u64())) {
                            lay.insert(id.clone(), (r as usize, c as usize));
                        }
                    }
                    self.layouts.insert(n.clone(), lay);
                }
            }
            _ => {}
        }
        self.info = info;
    }

    pub fn set_catalog(&mut self, cat: Catalog) {
        let mut idx = Index::default();
        for (k, i) in cat.items.iter().enumerate() {
            idx.by_id.insert(i.id.clone(), k);
            if let Some(f) = &i.form {
                idx.items_of.entry(f.clone()).or_default().push(k);
            }
            if let (Some(s), Some(f)) = (&i.store, &i.field) {
                idx.by_field.insert(format!("{s}/{f}"), k);
            }
        }
        for (k, f) in cat.forms.iter().enumerate() {
            idx.forms.insert(f.id.clone(), k);
            if let Some(p) = &f.parent {
                idx.kids.entry(p.clone()).or_default().push(f.id.clone());
            }
        }
        self.idx = idx;
        self.cat = Some(cat);
    }

    /// The starting point: what the values shown (and saved) come from.
    pub fn apply_seed(&mut self, r: SeedValues) {
        self.values = r.values;
        self.seed = Some(r.seed);
        self.text_editable = r.text_editable.into_iter().collect();
        self.pending.clear();
        self.saved = None;
        self.errors.clear();
    }

    fn error(&mut self, title: &str, text: &str) {
        self.dialog = Some(Dialog::Error { title: if title.is_empty() { "Something went wrong".into() } else { title.into() }, text: text.into() });
    }

    fn load_snaps(&mut self) {
        self.bg(
            |api| api.snapshots(),
            |a, r| match r {
                Ok(s) => {
                    a.snaps = Some(s);
                    a.load_last_diff();
                }
                Err(e) => a.error("", &e),
            },
        );
    }

    fn load_profiles(&mut self) {
        self.bg(
            |api| api.profiles(),
            |a, r| {
                a.profiles_reading = false;
                match r {
                    Ok(p) => a.profiles = Some(p),
                    Err(e) => a.error("", &e),
                }
            },
        );
    }

    fn load_last_diff(&mut self) {
        let Some(s) = self.snaps.as_ref().and_then(|s| s.first()).map(|s| s.name.clone()) else {
            self.last_diff = None;
            return;
        };
        self.bg(move |api| (s.clone(), api.snapshot_diff(&s)), |a, (s, r)| a.last_diff = r.ok().map(|d| (s, d.len())));
    }

    fn load_fw(&mut self) {
        self.fw.list_error.clear();
        self.bg(|api| (api.fw_status(), api.fw_releases()), |a, (s, r)| {
            a.fw.status = Some(s);
            match r {
                Ok(r) => a.fw.releases = Some(r),
                Err(e) => {
                    a.fw.list_error = e;
                    a.fw.releases = Some(vec![]);
                }
            }
        });
    }

    fn load_status(&mut self) {
        self.bg(|api| api.fw_status(), |a, s| a.fw.status = Some(s));
    }

    pub fn on_live(&mut self, l: Live) {
        if ok_live(&l) {
            let p = self.peak.unwrap_or_default();
            let mut n = Peak { w: p.w.max(l.package_w.unwrap_or(0.0)), mhz: p.mhz };
            if let Some((_, m)) = busiest(&l) && m > p.mhz {
                n.mhz = m;
            }
            self.peak = Some(n);
        }
        self.live = Some(l);
    }

    // ------------------------------------------------------------------------------------------------ catalogue

    fn cat(&self) -> &Catalog {
        self.cat.as_ref().expect("catalogue")
    }

    fn item(&self, id: &str) -> Option<&Item> {
        self.idx.by_id.get(id).map(|&k| &self.cat().items[k])
    }

    fn form_title(&self, fid: &str) -> String {
        self.idx.forms.get(fid).and_then(|&k| self.cat().forms[k].title.clone()).unwrap_or_default()
    }

    fn pend(&self, id: &str) -> Option<&PV> {
        self.pending.iter().find(|p| p.0 == id).map(|p| &p.1)
    }

    fn is_pending(&self, id: &str) -> bool {
        self.pending.iter().any(|p| p.0 == id)
    }

    /// The value an item has with the changes not written yet.
    fn getv(&self, id: &str) -> Option<u64> {
        match self.pend(id) {
            Some(PV::N(v)) => Some(*v),
            _ => self.values.numbers.get(id).copied(),
        }
    }

    fn derive(&mut self) {
        let Some(cat) = self.cat.as_ref() else { return };
        let get = |id: &str| match self.pending.iter().find(|p| p.0 == id) {
            Some((_, PV::N(v))) => Some(*v),
            _ => self.values.numbers.get(id).copied(),
        };
        let vis = cat.items.iter().map(|i| item_visibility(i, &get)).collect();
        let form_hidden = cat.forms.iter().map(|f| (f.id.clone(), visibility(&f.cond, &get).hidden)).collect();
        self.d = Derived { vis, form_hidden };
    }

    fn vis(&self, id: &str) -> Visibility {
        self.idx.by_id.get(id).and_then(|&k| self.d.vis.get(k).copied()).unwrap_or_default()
    }

    fn form_hidden(&self, fid: &str) -> bool {
        self.d.form_hidden.get(fid).copied().unwrap_or(false)
    }

    fn subtree(&self, fid: &str) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = vec![];
        let mut stack = vec![fid.to_string()];
        // Depth first in the order of the catalogue, as the web UI walked it.
        fn walk(a: &App, f: &str, seen: &mut HashSet<String>, out: &mut Vec<String>) {
            if !seen.insert(f.to_string()) {
                return;
            }
            out.push(f.to_string());
            for k in a.idx.kids.get(f).into_iter().flatten() {
                walk(a, k, seen, out);
            }
        }
        stack.clear();
        walk(self, fid, &mut seen, &mut out);
        out
    }

    fn items_under(&self, fid: &str) -> Vec<usize> {
        self.subtree(fid).iter().flat_map(|f| self.idx.items_of.get(f).cloned().unwrap_or_default()).collect()
    }

    /// Whether a setting is in the lists: shown by the BIOS, or hidden ones included. The firmware's own data never is.
    fn listed(&self, k: usize) -> bool {
        let v = self.d.vis[k];
        !v.internal && (self.show_hidden || !v.hidden)
    }

    fn shown_items(&self, fid: &str) -> Vec<usize> {
        self.idx.items_of.get(fid).into_iter().flatten().copied().filter(|&k| self.listed(k)).collect()
    }

    fn count_shown(&self, fid: &str) -> usize {
        self.subtree(fid).iter().filter(|f| self.show_hidden || !self.form_hidden(f)).map(|f| self.shown_items(f).len()).sum()
    }

    /// With the hidden settings listed: how many of a page's the BIOS never shows.
    fn extra_text(&self, fid: &str) -> String {
        let n: usize = self.subtree(fid).iter().flat_map(|f| self.shown_items(f)).filter(|&k| self.cat().items[k].never_shown).count();
        if self.show_hidden && n > 0 { format!(" The BIOS never shows {n} of them (violet).") } else { String::new() }
    }

    /// What the mark of a setting the BIOS never shows says: a setting of the same name can be in another menu.
    fn never_shown_tip(&self, it: &Item) -> String {
        let name = |i: &Item| i.prompt.trim_matches([' ', '-']).to_string();
        let own = name(it);
        let other = self.cat().items.iter().enumerate().find(|(k, i)| {
            let v = self.d.vis[*k];
            !i.never_shown && !v.hidden && name(i).eq_ignore_ascii_case(&own) && !i.form.as_deref().is_some_and(|f| self.crumbs(f).iter().any(|c| self.form_hidden(c)))
        });
        match other {
            Some((_, i)) => format!("Hidden for every value of the other settings. The BIOS shows another setting of this name in {}.", self.path_text(i)),
            None => "Hidden for every value of the other settings. The BIOS may ignore a change.".into(),
        }
    }

    fn page_never_shown(&self, fid: &str) -> bool {
        self.idx.forms.get(fid).is_some_and(|&k| self.cat().forms[k].never_shown)
    }

    fn pending_under(&self, fid: &str) -> usize {
        let ids: HashSet<&str> = self.items_under(fid).into_iter().map(|k| self.cat().items[k].id.as_str()).collect();
        self.pending.iter().filter(|p| ids.contains(p.0.as_str())).count()
    }

    fn child_forms(&self, fid: &str) -> Vec<String> {
        self.idx.kids.get(fid).into_iter().flatten().filter(|k| (self.show_hidden || !self.form_hidden(k)) && self.count_shown(k) > 0).cloned().collect()
    }

    fn crumbs(&self, fid: &str) -> Vec<String> {
        let mut out = vec![];
        let mut f = Some(fid.to_string());
        let mut guard = 0;
        while let Some(x) = f {
            let Some(&k) = self.idx.forms.get(&x) else { break };
            if guard >= 20 {
                break;
            }
            guard += 1;
            out.insert(0, x.clone());
            if ROOTS.contains(&x.as_str()) {
                break;
            }
            f = self.cat().forms[k].parent.clone();
        }
        out
    }

    fn path_text(&self, item: &Item) -> String {
        item.form.as_deref().map(|f| self.crumbs(f).iter().map(|c| self.form_title(c)).collect::<Vec<_>>().join(" › ")).unwrap_or_default()
    }

    /// A setting can be saved in a profile when its store is one of the profile's stores; an ASUS text field also
    /// needs its number partner (then both change together). An empty slot is not used by the BIOS.
    fn editable(&self, it: &Item) -> bool {
        it.store.as_ref().is_some_and(|s| self.info.profile_stores.contains(s)) && !it.internal && !it.permanent && !self.vis(&it.id).unused && it.kind != "password" && (it.kind != "string" || self.text_editable.contains(&it.id))
    }

    /// The options an item shows now (options can have their own conditions).
    fn options_of(&self, item: &Item) -> Vec<(u64, String)> {
        let get = |id: &str| self.getv(id);
        item.options
            .iter()
            .filter_map(|o| {
                let v = o.get(0)?.as_u64()?;
                let l = o.get(1)?.as_str()?.to_string();
                let hidden = o.get(2).and_then(|c| serde_json::from_value::<Vec<biostuner_core::catalog::Cond>>(c.clone()).ok()).is_some_and(|c| visibility(&c, &get).hidden);
                (!hidden).then_some((v, l))
            })
            .collect()
    }

    fn aod(&self, prompt: &str) -> Option<&Item> {
        let items = &self.cat().items;
        items
            .iter()
            .enumerate()
            .find(|(k, i)| i.store.as_deref() == Some("AodSetupRpl") && i.prompt == prompt && !self.d.vis[*k].hidden)
            .map(|(_, i)| i)
            .or_else(|| items.iter().find(|i| i.store.as_deref() == Some("AodSetupRpl") && i.prompt == prompt))
    }

    /// An AMD Overclocking setting by its prompt: its label now and whether it is changing.
    fn fact(&self, prompt: &str) -> (String, bool) {
        match self.aod(prompt) {
            Some(it) => (label_of(it, self.getv(&it.id)), self.is_pending(&it.id)),
            None => ("–".into(), false),
        }
    }

    fn field(&self, store: &str, f: &str) -> Option<&Item> {
        self.idx.by_field.get(&format!("{store}/{f}")).map(|&k| &self.cat().items[k])
    }

    /// A store's Curve Optimizer as 16 signed offsets (stored values with the changes not written yet), or None
    /// when its mode is Disable/Auto: (mode, values, label). Ai Tweaker and AMD Overclocking use the same names.
    fn co_of(&self, store: &str) -> Option<(u64, Vec<Option<i64>>, String)> {
        let val = |f: &str| self.field(store, f).and_then(|it| self.getv(&it.id));
        let signed = |s: Option<u64>, m: Option<u64>| match (s, m) {
            (Some(s), Some(m)) => Some(if s == 1 { -(m as i64) } else { m as i64 }),
            _ => None,
        };
        let mode = val("AodCurveOptimizer")?;
        if mode == 0 {
            return None;
        }
        let vals = (0..16)
            .map(|k| match mode {
                1 => signed(val("AodAllCoreCurveOptimizerSign"), val("AodAllCoreCurveOptimizerMagnitude")),
                2 => signed(val(&format!("AodPerCoreCurveOptimizerSign[{k}]")), val(&format!("AodPerCoreCurveOptimizerMagnitude[{k}]"))),
                _ => signed(val(&format!("AodPerCcdCurveOptimizerSign[{}]", k >> 3)), val(&format!("AodPerCcdCurveOptimizerMagnitude[{}]", k >> 3))),
            })
            .collect();
        let label = match mode {
            1 => "All Cores".to_string(),
            2 => "Per Core".to_string(),
            3 => "Per CCD".to_string(),
            m => m.to_string(),
        };
        Some((mode, vals, label))
    }

    fn rated_boost(&self) -> Option<u64> {
        let cpu = &self.info.system.cpu;
        let words: Vec<&str> = cpu.split_whitespace().collect();
        let k = words.iter().position(|w| *w == "Ryzen")?;
        let model = words.get(k + 2)?;
        RATED_BOOST.iter().find(|(m, _)| m == model).map(|(_, v)| *v)
    }

    /// The active boost override: AMD Overclocking's when its control is not Disabled, signed by Positive/Negative.
    fn boost_override(&self) -> i64 {
        let ctl = self.aod("CPU Boost Clock Override").and_then(|i| self.getv(&i.id));
        let mhz = self.aod("Max CPU Boost Clock Override(+)").and_then(|i| self.getv(&i.id)).unwrap_or(0) as i64;
        match ctl {
            Some(1) => mhz,
            Some(2) => -mhz,
            _ => 0,
        }
    }

    // ------------------------------------------------------------------------------------------------ navigation

    /// Opens a page and puts it into the history: the pages ahead of the current one are dropped, as in a browser.
    pub fn go(&mut self, v: View) {
        if self.history.get(self.at) != Some(&v) {
            self.history.truncate(self.at + 1);
            self.history.push(v.clone());
            if self.history.len() > 100 {
                self.history.remove(0);
            }
            self.at = self.history.len() - 1;
        }
        self.show(v);
    }

    pub fn back(&mut self) {
        if self.at > 0 {
            self.at -= 1;
            self.show(self.history[self.at].clone());
        }
    }

    pub fn forward(&mut self) {
        if self.at + 1 < self.history.len() {
            self.at += 1;
            self.show(self.history[self.at].clone());
        }
    }

    /// A page of the BIOS that no longer exists (an imported catalogue) is skipped by the history's buttons.
    fn show(&mut self, v: View) {
        if let View::Form(f) = &v {
            for c in self.crumbs(f) {
                self.expanded.insert(c);
            }
        }
        self.view = v.clone();
        self.query.clear();
        if let Some(ui) = self.ui() {
            ui.set_query("".into());
        }
        match v {
            View::Snapshots => self.load_snaps(),
            View::Profiles => self.load_profiles(),
            View::Settings => {
                self.drives = Some(self.api.drives());
                self.catalogs = Some(self.api.catalogues());
            }
            View::Firmware => {
                self.fw.status = None;
                self.load_fw();
            }
            _ => {}
        }
        self.scroll_token += 1;
    }

    pub fn nav_go(&mut self, key: &str) {
        let v = match key {
            "overview" => View::Overview,
            "firmware" => View::Firmware,
            "profiles" => View::Profiles,
            "snapshots" => View::Snapshots,
            "settings" => View::Settings,
            k => match k.strip_prefix("form:") {
                Some(f) => View::Form(f.into()),
                None => return,
            },
        };
        self.go(v);
    }

    pub fn nav_twist(&mut self, key: &str) {
        if let Some(f) = key.strip_prefix("form:") {
            if !self.expanded.remove(f) {
                self.expanded.insert(f.into());
            }
        }
    }

    pub fn search(&mut self, q: &str) {
        self.query = q.into();
    }

    // ------------------------------------------------------------------------------------------------ changes

    pub fn set_pending(&mut self, id: &str, v: Option<PV>) {
        let Some(item) = self.item(id).cloned() else { return };
        // Two questions can share a field (the same option on two pages): keep one pending change per field.
        let same: Vec<String> = self
            .pending
            .iter()
            .filter(|(k, _)| k != id && self.item(k).is_some_and(|o| o.store == item.store && o.offset == item.offset))
            .map(|(k, _)| k.clone())
            .collect();
        self.pending.retain(|(k, _)| !same.contains(k));
        let now = match &v {
            Some(PV::T(_)) => self.values.texts.get(id).cloned().map(PV::T),
            _ => self.values.numbers.get(id).copied().map(PV::N),
        };
        match v {
            Some(v) if Some(&v) != now.as_ref() => match self.pending.iter_mut().find(|p| p.0 == id) {
                Some(p) => p.1 = v,
                None => self.pending.push((id.into(), v)),
            },
            _ => self.pending.retain(|p| p.0 != id),
        }
        self.saved = None;
    }

    /// A choice or number set from a setting's control: no change when it is the stored value.
    fn pick_value(&mut self, id: &str, v: u64) {
        self.errors.remove(id);
        self.set_pending(id, Some(PV::N(v)));
    }

    pub fn setting_pick(&mut self, id: &str, k: usize) {
        if let Some(v) = self.choice_values.get(id).and_then(|l| l.get(k)).copied() {
            self.pick_value(id, v);
        }
    }

    pub fn setting_commit(&mut self, id: &str, text: &str) {
        let Some(item) = self.item(id).cloned() else { return };
        if item.kind == "string" {
            // ASUS text fields (Ai Tweaker timings): "Auto" or a whole number; the number field beside it changes too.
            let t = text.trim();
            let now = self.values.texts.get(id).cloned();
            if t.eq_ignore_ascii_case("auto") {
                self.errors.remove(id);
                self.set_pending(id, if now.as_deref() == Some("Auto") { None } else { Some(PV::T("Auto".into())) });
                return;
            }
            if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit()) {
                self.errors.insert(id.into(), "Auto or an integer".into());
                return;
            }
            let v = t.trim_start_matches('0');
            let v = if v.is_empty() { "0" } else { v }.to_string();
            self.errors.remove(id);
            self.set_pending(id, if now.as_deref() == Some(v.as_str()) { None } else { Some(PV::T(v)) });
            return;
        }
        let t: String = text.trim().chars().filter(|c| !matches!(c, '_' | ',' | ' ' | '\t')).collect();
        if t.is_empty() {
            return;
        }
        let Ok(v) = t.parse::<u64>() else {
            self.errors.insert(id.into(), "a whole number".into());
            return;
        };
        let lo = item.min.unwrap_or(0);
        let hi = item.max.unwrap_or(u64::MAX);
        let step = item.step.unwrap_or(0);
        if v < lo || v > hi {
            self.errors.insert(id.into(), format!("{} to {}", thousands(lo), thousands(hi)));
            return;
        }
        if step > 1 && (v - lo) % step != 0 {
            self.errors.insert(id.into(), format!("in steps of {step}"));
            return;
        }
        self.pick_value(id, v);
    }

    pub fn setting_undo(&mut self, id: &str) {
        self.errors.remove(id);
        self.set_pending(id, None);
    }

    pub fn setting_reset(&mut self, id: &str) {
        if let Some(d) = self.item(id).and_then(|i| i.default) {
            self.pick_value(id, d);
        }
    }

    pub fn setting_help(&mut self, id: &str) {
        if !self.help_open.remove(id) {
            self.help_open.insert(id.into());
        }
    }

    pub fn setting_path(&mut self, id: &str) {
        if let Some(f) = self.item(id).and_then(|i| i.form.clone()) {
            self.go(View::Form(f));
        }
    }

    fn per_core(&self, fid: &str) -> (Vec<Item>, Vec<Item>) {
        let all: Vec<&Item> = self.idx.items_of.get(fid).into_iter().flatten().map(|&k| &self.cat().items[k]).filter(|i| i.id.starts_with("aod/percore-")).collect();
        (all.iter().filter(|i| i.id.contains("-sign-")).map(|i| (*i).clone()).collect(), all.iter().filter(|i| i.id.contains("-magnitude-")).map(|i| (*i).clone()).collect())
    }

    fn core_signed(&self, signs: &[Item], mags: &[Item], k: usize) -> Option<i64> {
        let s = self.getv(&signs.get(k)?.id)?;
        let m = self.getv(&mags.get(k)?.id)? as i64;
        Some(if s == 1 { -m } else { m })
    }

    fn core_set(&mut self, signs: &[Item], mags: &[Item], k: usize, n: i64) {
        self.set_pending(&signs[k].id, Some(PV::N(if n < 0 { 1 } else { 0 })));
        self.set_pending(&mags[k].id, Some(PV::N(n.unsigned_abs())));
    }

    pub fn core_step(&mut self, k: usize, d: i64) {
        let View::Form(fid) = self.view.clone() else { return };
        let (signs, mags) = self.per_core(&fid);
        if k >= signs.len() || k >= mags.len() {
            return;
        }
        let max = mags[k].max.unwrap_or(60) as i64;
        let n = (self.core_signed(&signs, &mags, k).unwrap_or(0) + d).clamp(-max, max);
        self.core_set(&signs, &mags, k, n);
    }

    pub fn core_commit(&mut self, k: usize, t: &str) {
        let View::Form(fid) = self.view.clone() else { return };
        let (signs, mags) = self.per_core(&fid);
        if k >= signs.len() || k >= mags.len() {
            return;
        }
        let max = mags[k].max.unwrap_or(60) as i64;
        let s = t.trim().trim_start_matches('+').replace('−', "-");
        match s.parse::<i64>() {
            Ok(v) if v.abs() <= max => {
                self.core_errors.remove(&k);
                self.core_set(&signs, &mags, k, v);
            }
            _ => {
                self.core_errors.insert(k, format!("−{max} to +{max}"));
            }
        }
    }

    /// Puts Ai Tweaker's stored Curve Optimizer (what applies while AMD Overclocking's is Disable) into AMD
    /// Overclocking's per-core values, so the one menu holds it.
    pub fn copy_ai(&mut self) {
        let View::Form(fid) = self.view.clone() else { return };
        let Some((mode, vals, _)) = self.co_of("VARSTORE_OCMR_SETTINGS_NAME") else { return };
        let (signs, mags) = self.per_core(&fid);
        for (k, v) in vals.iter().enumerate() {
            let (Some(sign), Some(mag), Some(v)) = (signs.get(k), mags.get(k), v) else { continue };
            // The sign as Ai Tweaker stores it (a magnitude of 0 keeps its sign), so equal values make no change.
            let s = if mode == 2 { self.field("VARSTORE_OCMR_SETTINGS_NAME", &format!("AodPerCoreCurveOptimizerSign[{k}]")).and_then(|i| self.getv(&i.id)) } else { None };
            let s = s.unwrap_or(if *v < 0 { 1 } else { 0 });
            let (sid, mid) = (sign.id.clone(), mag.id.clone());
            self.set_pending(&sid, Some(PV::N(s)));
            self.set_pending(&mid, Some(PV::N(v.unsigned_abs())));
        }
        if let Some(m) = self.field("AodSetupRpl", "AodCurveOptimizer").cloned()
            && self.getv(&m.id) != Some(2)
        {
            self.set_pending(&m.id, Some(PV::N(2)));
        }
    }

    pub fn discard_all(&mut self) {
        self.pending.clear();
        self.saved = None;
    }

    pub fn toggle_changes(&mut self) {
        self.changes_hidden = !self.changes_hidden;
        self.api.set_changes_hidden(self.changes_hidden);
    }

    // ------------------------------------------------------------------------------------------------ seeds and saving

    fn use_seed(&mut self, cmd: SeedCmd) {
        let r = match &cmd {
            SeedCmd::Bios => self.api.seed_bios(),
            SeedCmd::Cmo(p) => self.api.seed_cmo(p),
            SeedCmd::Snapshot(n) => self.api.seed_snapshot(n),
        };
        match r {
            Ok(v) => {
                let carried = v.seed.carry.is_some();
                self.apply_seed(v);
                self.dialog = carried.then_some(Dialog::Carried);
            }
            Err(e) => self.error("Could not read it", &e),
        }
    }

    pub fn start_from(&mut self, cmd: SeedCmd) {
        if self.pending.is_empty() {
            self.use_seed(cmd);
        } else {
            self.dialog = Some(Dialog::Discard(cmd));
        }
    }

    pub fn open_cmo(&mut self) {
        let start = self.info.drive.as_ref().map(|d| format!("{d}\\"));
        if let Some(p) = self.api.pick(Pick::Cmo, start) {
            self.start_from(SeedCmd::Cmo(p));
        }
    }

    pub fn open_save(&mut self) {
        if self.info.drive.is_none() {
            self.error("Choose a drive first", "No drive set. Settings › Drive for profiles and BIOS files.");
            return;
        }
        let name = match &self.seed {
            Some(s) if s.kind == "cmo" => {
                let l = &s.label;
                let base = if l.to_lowercase().ends_with(".cmo") { &l[..l.len() - 4] } else { l.as_str() };
                base.chars().take(14).collect()
            }
            _ => String::new(),
        };
        self.dialog = Some(Dialog::Save { name, replace: false });
    }

    fn name_ok(n: &str) -> bool {
        let n = n.trim();
        !n.is_empty() && n.len() <= 14 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    }

    fn edits(&self) -> Vec<Edit> {
        self.pending
            .iter()
            .filter(|(id, _)| self.item(id).is_some())
            .map(|(id, v)| match v {
                PV::N(n) => Edit { id: id.clone(), value: Some(*n), text: None },
                PV::T(t) => Edit { id: id.clone(), value: None, text: Some(t.clone()) },
            })
            .collect()
    }

    /// What to check before the changes are saved (advice.rs).
    pub fn save_warnings(&self) -> Vec<String> {
        let ids: Vec<&str> = self.pending.iter().map(|p| p.0.as_str()).collect();
        let text = |id: &str| match self.pend(id) {
            Some(PV::T(t)) => Some(t.clone()),
            _ => self.values.texts.get(id).cloned(),
        };
        advice::warnings(self.cat(), &ids, &advice::Values { number: &|id| self.getv(id), text: &text })
    }

    fn do_save(&mut self) {
        let Some(Dialog::Save { name, replace }) = self.dialog.clone() else { return };
        if !Self::name_ok(&name) {
            return;
        }
        let edits = self.edits();
        self.busy = "Saving…".into();
        match self.api.write_cmo(name.trim(), &edits, replace) {
            Ok(w) => match self.api.seed_cmo(&w.path) {
                // The saved file is the new starting point: the changes are in it now.
                Ok(v) => {
                    self.apply_seed(v);
                    self.saved = Some(w);
                    self.dialog = None;
                    self.changes_hidden = false;
                    self.load_profiles();
                }
                Err(e) => self.error("The profile was not written", &e),
            },
            Err(e) => self.error("The profile was not written", &e),
        }
        self.busy.clear();
    }

    pub fn dialog_close(&mut self) {
        self.dialog = None;
    }

    pub fn dialog_edit(&mut self, t: &str) {
        if let Some(Dialog::Save { name, .. }) = &mut self.dialog {
            *name = t.to_string();
        }
    }

    pub fn dialog_flag(&mut self, v: bool) {
        if let Some(Dialog::Save { replace, .. }) = &mut self.dialog {
            *replace = v;
        }
    }

    pub fn dialog_action(&mut self, a: &str) {
        match a {
            "save" => self.do_save(),
            "seed-bios" => self.start_from(SeedCmd::Bios),
            "seed-cmo" => self.open_cmo(),
            "seed-snapshot" => {
                self.dialog = None;
                self.go(View::Snapshots);
            }
            "discard" => {
                if let Some(Dialog::Discard(cmd)) = self.dialog.clone() {
                    self.use_seed(cmd);
                }
            }
            "restart" => {
                if let Some(Dialog::Restart(fw)) = self.dialog.clone() {
                    self.dialog = None;
                    if let Err(e) = self.api.restart(fw) {
                        self.error("", &e);
                    }
                }
            }
            "restart-app" => self.api.restart_app(),
            "delsnap" => {
                if let Some(Dialog::DelSnap(n)) = self.dialog.clone() {
                    self.dialog = None;
                    match self.api.snapshot_delete(&n) {
                        Ok(()) => self.load_snaps(),
                        Err(e) => self.error("", &e),
                    }
                }
            }
            "fwput" => self.fw_put(),
            a => {
                if let Some(label) = a.strip_prefix("add:")
                    && let Some((id, _)) = CARDS.iter().find(|c| c.1 == label)
                {
                    let mut l = self.cards.clone();
                    l.push(id.to_string());
                    self.save_cards(l);
                    self.dialog = None;
                }
            }
        }
    }

    // ------------------------------------------------------------------------------------------------ profiles, snapshots, settings

    pub fn reread_profiles(&mut self) {
        self.profiles_reading = true;
        self.load_profiles();
    }

    pub fn take_snap(&mut self) {
        match self.api.snapshot_take("taken by hand") {
            Ok(_) => self.load_snaps(),
            Err(e) => self.error("", &e),
        }
    }

    pub fn compare_snap(&mut self, name: &str) {
        if self.snap_diff.remove(name).is_some() {
            return;
        }
        let n = name.to_string();
        self.bg(move |api| (n.clone(), api.snapshot_diff(&n)), |a, (n, r)| match r {
            Ok(d) => {
                a.snap_diff.insert(n, d);
            }
            Err(e) => a.error("", &e),
        });
    }

    pub fn choose_snap_dir(&mut self) {
        if let Some(p) = self.api.pick(Pick::SnapshotFolder, Some(self.info.snapshot_dir.clone())) {
            self.move_snaps(Some(p));
        }
    }

    pub fn move_snaps(&mut self, path: Option<String>) {
        match self.api.set_snapshot_dir(path.clone()) {
            Ok(d) => {
                self.info.snapshot_dir = d;
                self.info.snapshot_custom = path.is_some();
                self.load_snaps();
            }
            Err(e) => self.error("The snapshots were not moved", &e),
        }
    }

    pub fn import_catalogue(&mut self) {
        let Some(p) = self.api.pick(Pick::Catalogue, None) else { return };
        match self.api.catalogue_import(&p) {
            Ok(r) => {
                self.dialog = Some(Dialog::CatImported(r));
                self.catalogs = Some(self.api.catalogues());
            }
            Err(e) => self.error("The catalogue was not imported", &e),
        }
    }

    pub fn set_guide(&mut self, shown: bool) {
        self.guide_hidden = !shown;
        self.api.set_guide_hidden(self.guide_hidden);
    }

    pub fn drive_pick(&mut self, k: usize) {
        let d = self.drive_values.get(k).cloned().flatten();
        self.api.set_drive(d.clone());
        self.info.drive = d;
        self.load_profiles();
    }

    pub fn open_folder(&mut self, name: &str) {
        if let Err(e) = self.api.open_folder(name) {
            self.error("", &e);
        }
    }

    // ------------------------------------------------------------------------------------------------ BIOS update

    pub fn fw_check(&mut self) {
        self.load_fw();
    }

    pub fn fw_download(&mut self, version: &str) {
        let Some(r) = self.fw.releases.as_ref().and_then(|l| l.iter().find(|r| r.version == version)).cloned() else { return };
        self.fw.busy = r.version.clone();
        self.fw.progress = None;
        self.fw.checked = None;
        self.fw.put_path.clear();
        if self.sync {
            let res = self.api.fw_download(&r, &|_, _| {});
            self.fw_downloaded(res);
            return;
        }
        let api = self.api.clone();
        std::thread::spawn(move || {
            let res = api.fw_download(&r, &|done, total| {
                let _ = slint::invoke_from_event_loop(move || with_app(move |a| a.fw.progress = Some((done, total))));
            });
            let _ = slint::invoke_from_event_loop(move || with_app(move |a| a.fw_downloaded(res)));
        });
    }

    fn fw_downloaded(&mut self, r: Result<Checked, String>) {
        match r {
            Ok(c) => {
                if c.catalogue_ok && !self.info.catalogues.contains(&c.version) {
                    self.info.catalogues.push(c.version.clone());
                }
                self.fw.checked = Some(c);
            }
            Err(e) => self.error("", &e),
        }
        self.fw.busy.clear();
        self.fw.progress = None;
    }

    pub fn fw_confirm(&mut self) {
        if let Some(c) = self.fw.checked.clone() {
            self.dialog = Some(Dialog::FwPut(c));
        }
    }

    fn fw_put(&mut self) {
        let Some(Dialog::FwPut(c)) = self.dialog.clone() else { return };
        self.dialog = None;
        self.fw.busy = c.version.clone();
        match self.api.fw_put(&c) {
            Ok(p) => {
                self.fw.put_path = p;
                self.fw.checked = None;
                self.load_status();
            }
            Err(e) => self.error("", &e),
        }
        self.fw.busy.clear();
    }

    pub fn fw_remove(&mut self, name: &str) {
        match self.api.fw_remove(name) {
            Ok(()) => self.load_status(),
            Err(e) => self.error("", &e),
        }
    }

    pub fn fw_desc(&mut self, v: &str) {
        if !self.fw.desc_open.remove(v) {
            self.fw.desc_open.insert(v.into());
        }
    }

    // ------------------------------------------------------------------------------------------------ overview

    fn save_overview(&mut self) {
        let layouts: serde_json::Map<String, serde_json::Value> = self
            .layouts
            .iter()
            .map(|(n, l)| (n.clone(), serde_json::Value::Object(l.iter().map(|(id, (r, c))| (id.clone(), serde_json::json!([r, c]))).collect())))
            .collect();
        self.api.set_overview(serde_json::json!({ "cards": self.cards, "layouts": layouts }));
    }

    /// Cards added or removed: every layout keeps its other cards where they are.
    fn save_cards(&mut self, list: Vec<String>) {
        for l in self.layouts.values_mut() {
            l.retain(|id, _| list.contains(id));
        }
        self.cards = list;
        self.save_overview();
    }

    pub fn toggle_pin(&mut self) {
        let View::Form(fid) = &self.view else { return };
        let key = format!("form:{fid}");
        let list = if self.cards.contains(&key) { self.cards.iter().filter(|c| **c != key).cloned().collect() } else { [self.cards.clone(), vec![key]].concat() };
        self.save_cards(list);
    }

    pub fn card_remove(&mut self, id: &str) {
        let list = self.cards.iter().filter(|c| *c != id).cloned().collect();
        self.save_cards(list);
    }

    /// The layout for the current column count: the stored one made valid, else the reading order of another one.
    fn lay(&self) -> Layout {
        let key = self.cols.to_string();
        match self.layouts.get(&key) {
            Some(own) => layout::normalise(own, &self.cards, self.cols),
            None => match self.layouts.values().next() {
                Some(other) => layout::from_reading_order(other, &self.cards, self.cols),
                None => layout::normalise(&Layout::new(), &self.cards, self.cols),
            },
        }
    }

    fn col_w(&self) -> f32 {
        (self.grid_w - GAP * (self.cols as f32 - 1.0)) / self.cols as f32
    }

    pub fn grid_width(&mut self, w: f32) {
        if (w - self.grid_w).abs() < 0.5 {
            return;
        }
        self.grid_w = w;
        self.cols = layout::cols_for(w);
    }

    fn cell_at(&self, x: f32, y: f32, rows: usize) -> Option<(usize, usize)> {
        if self.row_h <= 0.0 {
            return None;
        }
        let c = ((x + 6.0) / (self.col_w() + GAP)).floor();
        let r = ((y + 6.0) / (self.row_h + GAP)).floor();
        if c < 0.0 || c >= self.cols as f32 || r < 0.0 || r > rows as f32 {
            return None;
        }
        Some((r as usize, c as usize))
    }

    pub fn card_press(&mut self, id: &str, x: f32, y: f32) {
        let l = self.lay();
        let Some(&(r, c)) = l.get(id) else { return };
        let (cx, cy) = (c as f32 * (self.col_w() + GAP), r as f32 * (self.row_h + GAP));
        self.drag = Some(Drag { id: id.into(), x0: x, y0: y, dx: x - cx, dy: y - cy, active: false, ghost: (cx, cy), drop: None });
    }

    pub fn card_drag(&mut self, x: f32, y: f32) {
        let rows = layout::rows_of(&self.lay());
        let Some(d) = self.drag.as_mut() else { return };
        if !d.active && ((x - d.x0).powi(2) + (y - d.y0).powi(2)).sqrt() < 5.0 {
            return;
        }
        d.active = true;
        d.ghost = (x - d.dx, y - d.dy);
        let drop = self.cell_at(x, y, rows);
        if let Some(d) = self.drag.as_mut() {
            d.drop = drop;
        }
    }

    pub fn card_release(&mut self) {
        if let Some(d) = self.drag.take()
            && d.active
            && let Some((r, c)) = d.drop
        {
            let l = layout::move_card(&self.lay(), &d.id, r, c, self.cols);
            self.layouts.insert(self.cols.to_string(), l);
            self.save_overview();
        }
    }

    pub fn card_open(&mut self, id: &str) {
        match id {
            "pbo" => self.go(View::Form("aod/0x104".into())),
            "co" => {
                let f = self.field("AodSetupRpl", "AodCurveOptimizer").and_then(|i| i.form.clone()).unwrap_or_else(|| "aod/0x104".into());
                self.go(View::Form(f));
            }
            "memory" => self.go(View::Form("aod/0x103".into())),
            "snapshots" => self.go(View::Snapshots),
            "profiles" => self.go(View::Profiles),
            k => {
                if let Some(f) = k.strip_prefix("form:") {
                    self.go(View::Form(f.into()));
                }
            }
        }
    }

    pub fn card_act(&mut self, id: &str) {
        match id {
            "bios" => self.go(View::Firmware),
            "cpu" => self.peak = None,
            "snapshots" => match self.last_diff.clone() {
                Some((n, _)) => {
                    self.go(View::Snapshots);
                    self.compare_snap(&n);
                }
                None => self.take_snap(),
            },
            "profiles" => self.reread_profiles(),
            _ => {}
        }
    }

    pub fn card_list(&mut self, id: &str, k: usize) {
        if id == "profiles" {
            if let Some(p) = self.profile_rows.get(k).cloned() {
                self.start_from(SeedCmd::Cmo(p));
            }
        } else {
            self.card_open(id);
        }
    }

    pub fn card_more(&mut self, id: &str) {
        self.card_open(id);
    }

    pub fn add_card(&mut self) {
        self.dialog = Some(Dialog::AddCard);
    }

    /// The notice of the overview: a key (what it is about, for closing it), its text and what its button does.
    fn notice(&self) -> Option<(String, NoticeData)> {
        let installed = &self.info.system.bios;
        let closed = |k: &str| self.info.notices_closed.iter().any(|c| c == k);
        // After a BIOS update: the snapshot taken before it holds the settings of the old version.
        let reason = format!("before the BIOS update to {installed}");
        if let Some(m) = self.snaps.as_ref().and_then(|l| l.iter().find(|m| m.reason == reason && &m.bios != installed && !closed(&format!("carry:{}", m.name)))) {
            return Some((
                format!("carry:{}", m.name),
                NoticeData {
                    kind: sv("info"),
                    title: sv(format!("BIOS {installed} is installed: your settings of BIOS {} are in the snapshot of {}", m.bios, fmt_time(m.time))),
                    text: sv("BiosTuner carries them over to the new version as the values to start from. Nothing is written until you save a profile and load it in the BIOS."),
                    action: sv("Carry over"),
                },
            ));
        }
        // After a restart: whether the newest profile BiosTuner wrote is in the BIOS (once it was loaded).
        let newest = self.profiles.as_ref().and_then(|l| l.iter().filter(|p| p.check.is_some()).max_by_key(|p| p.check.as_ref().map(|c| c.written)));
        if let Some(p) = newest
            && let Some(c) = &p.check
            && ((c.outcome == "loaded" && c.total > 0) || c.outcome == "partly")
        {
            let key = format!("profile:{}:{}:{}:{}", p.name, c.written, c.outcome, c.missing.len());
            if !closed(&key) {
                let ok = c.outcome == "loaded";
                return Some((
                    key,
                    NoticeData {
                        kind: sv(if ok { "ok" } else { "warn" }),
                        title: sv(format!("Profile {}: {}", p.name, c.summary)),
                        text: sv(if ok { String::new() } else { format!("The BIOS holds other values for {}.", plural(c.missing.len(), "setting", "settings")) }),
                        action: sv(if ok { "" } else { "Show them" }),
                    },
                ));
            }
        }
        None
    }

    pub fn notice_act(&mut self) {
        let Some((key, _)) = self.notice() else { return };
        if let Some(name) = key.strip_prefix("carry:") {
            self.start_from(SeedCmd::Snapshot(name.into()));
        } else if let Some(rest) = key.strip_prefix("profile:") {
            let name = rest.split(':').next().unwrap_or_default();
            if let Some(p) = self.profiles.as_ref().and_then(|l| l.iter().find(|p| p.name == name && p.check.is_some())) {
                self.dialog = Some(Dialog::ProfileCheck(p.path.clone()));
            }
        }
    }

    pub fn profile_check(&mut self, path: &str) {
        self.dialog = Some(Dialog::ProfileCheck(path.into()));
    }

    pub fn notice_close(&mut self) {
        let Some((key, _)) = self.notice() else { return };
        self.api.close_notice(&key);
        self.info.notices_closed.push(key);
    }

    pub fn guide_hide(&mut self) {
        self.set_guide(false);
    }

    // ------------------------------------------------------------------------------------------------ render

    pub fn render(&mut self) {
        let Some(ui) = self.ui() else { return };
        self.derive();
        ui.set_is_max(ui.window().is_maximized());
        let searching = self.query.trim().chars().count() >= 2;
        let view = if !self.load_error.is_empty() {
            "error"
        } else if self.cat.is_none() || (!self.ready && self.view == View::Overview && !searching) {
            "loading"
        } else if searching {
            "search"
        } else {
            match self.view {
                View::Overview => "overview",
                View::Form(_) => "form",
                View::Firmware => "firmware",
                View::Profiles => "profiles",
                View::Snapshots => "snapshots",
                View::Settings => "settings",
            }
        };
        ui.set_view(sv(view));
        ui.set_error_text(sv(&self.load_error));
        ui.set_scroll_token(self.scroll_token);
        ui.set_can_back(self.at > 0);
        ui.set_can_forward(self.at + 1 < self.history.len());
        self.render_title(&ui);
        self.render_status(&ui);
        if self.cat.is_none() {
            return;
        }
        self.render_nav();
        self.render_changes(&ui);
        self.render_dialog(&ui);
        self.choice_values.clear();
        match view {
            "search" => self.render_search(&ui),
            "overview" => self.render_overview(&ui),
            "form" => self.render_form(&ui),
            "firmware" => self.render_fw(&ui),
            "profiles" => self.render_profiles(&ui),
            "snapshots" => self.render_snaps(&ui),
            "settings" => self.render_settings(&ui),
            _ => {}
        }
        ui.set_show_hidden(self.show_hidden);
    }

    fn render_title(&self, ui: &AppWindow) {
        ui.set_seed_label(sv(self.seed.as_ref().map(|s| s.label.as_str()).unwrap_or("…")));
        ui.set_save_label(sv(if self.busy.is_empty() { "Save" } else { &self.busy }));
        ui.set_save_enabled(self.seed.is_some() && self.busy.is_empty() && self.info.nvram_error.is_none());
        ui.set_save_tip(sv(format!("Writes all settings with the changes to {}\\NAME.CMO.", self.info.drive.as_deref().unwrap_or("the drive"))));
        ui.set_pending_n(self.pending.len() as i32);
        ui.set_changes_shown(!self.changes_hidden);
        ui.set_guide_drive(sv(self.info.drive.as_deref().unwrap_or("the drive")));
    }

    /// The status bar: what can change while the app runs, and a warning only when something is wrong.
    fn render_status(&self, ui: &AppWindow) {
        ui.set_st_bios(sv(format!("BIOS {}", if self.info.system.bios.is_empty() { "…" } else { &self.info.system.bios })));
        ui.set_st_warn(sv(if let Some(e) = &self.info.nvram_error {
            format!("Firmware variables not readable: {e}")
        } else if self.cat.is_some() && !self.info.bios_matches {
            format!("Catalogue for BIOS {}: .CMO writing off", self.info.catalogue_bios)
        } else {
            String::new()
        }));
        ui.set_st_values(sv(format!("Values from {}", self.seed.as_ref().map(|s| s.label.as_str()).unwrap_or("…"))));
        match &self.info.drive {
            Some(d) => {
                let n = self.profiles.as_ref().map(|p| p.iter().filter(|p| p.place == "drive").count());
                ui.set_st_drive(sv(match n {
                    Some(n) => format!("Drive {d} · {}", plural(n, "profile", "profiles")),
                    None => format!("Drive {d}"),
                }));
                ui.set_st_drive_warn(false);
            }
            None => {
                ui.set_st_drive(sv("No drive for profiles"));
                ui.set_st_drive_warn(true);
            }
        }
        ui.set_st_live(sv(match &self.live {
            Some(l) if ok_live(l) => {
                let w = fixed(l.package_w.unwrap_or(0.0), 0);
                let load = l.utility_pct.map(|u| format!(" · {} %", fixed(u, 0))).unwrap_or_default();
                match busiest(l) {
                    Some((_, m)) => format!("CPU {w} W · {} GHz{load}", fixed(m / 1000.0, 2)),
                    None => format!("CPU {w} W{load}"),
                }
            }
            _ => String::new(),
        }));
    }

    fn render_nav(&self) {
        let mut rows = vec![];
        let on_form = match &self.view {
            View::Form(f) => Some(f.clone()),
            _ => None,
        };
        let crumbs = on_form.as_ref().map(|f| self.crumbs(f)).unwrap_or_default();
        for (k, (title, entries)) in nav_sections().into_iter().enumerate() {
            if !title.is_empty() {
                rows.push(NavRow { key: sv(""), label: sv(title), head: true, depth: 0, ..Default::default() });
            }
            let _ = k;
            for (key, label, icon) in entries {
                let form = key.strip_prefix("form:");
                let on = match form {
                    Some(f) => on_form.as_deref() == Some(f),
                    None => {
                        let v = match key {
                            "overview" => View::Overview,
                            "firmware" => View::Firmware,
                            "profiles" => View::Profiles,
                            "snapshots" => View::Snapshots,
                            _ => View::Settings,
                        };
                        self.view == v
                    }
                };
                let inpath = form.is_some_and(|f| on_form.as_deref() != Some(f) && crumbs.first().map(String::as_str) == Some(f));
                let pending = match form {
                    Some(f) => self.pending_under(f),
                    None if key == "overview" => self.pending.len(),
                    None => 0,
                };
                let open = form.is_some_and(|f| self.expanded.contains(f));
                let kids = form.map(|f| self.child_forms(f)).unwrap_or_default();
                rows.push(NavRow { key: sv(key), label: sv(label), icon: sv(icon), depth: 0, on, inpath, pending: pending as i32, twist: !kids.is_empty(), open, head: false, extra: false });
                if open && let Some(f) = form {
                    self.branch(f, 1, &on_form, &crumbs, &mut rows);
                }
            }
        }
        sync(&self.m.nav, rows);
    }

    fn branch(&self, fid: &str, depth: i32, on_form: &Option<String>, crumbs: &[String], rows: &mut Vec<NavRow>) {
        for k in self.child_forms(fid) {
            let open = self.expanded.contains(&k);
            let has_kids = depth < 3 && !self.child_forms(&k).is_empty();
            rows.push(NavRow {
                key: sv(format!("form:{k}")),
                label: sv(self.form_title(&k)),
                icon: sv(""),
                depth,
                on: on_form.as_deref() == Some(k.as_str()),
                inpath: on_form.as_deref() != Some(k.as_str()) && crumbs.contains(&k),
                pending: self.pending_under(&k) as i32,
                twist: has_kids,
                open,
                head: false,
                extra: self.page_never_shown(&k),
            });
            if open && depth < 3 {
                self.branch(&k, depth + 1, on_form, crumbs, rows);
            }
        }
    }

    fn render_changes(&self, ui: &AppWindow) {
        let rows: Vec<Change> = self
            .pending
            .iter()
            .filter_map(|(id, v)| {
                let it = self.item(id)?;
                let (from, to) = match v {
                    PV::N(n) => (label_of(it, self.values.numbers.get(id).copied()), label_of(it, Some(*n))),
                    PV::T(t) => (self.values.texts.get(id).cloned().unwrap_or_else(|| "–".into()), t.clone()),
                };
                Some(Change { id: sv(id), name: sv(prompt_of(it)), path: sv(self.path_text(it)), from: sv(from), to: sv(to) })
            })
            .collect();
        sync(&self.m.changes, rows);
        match &self.saved {
            Some(w) => {
                ui.set_saved_title(sv(format!("Saved {}", w.path)));
                ui.set_saved_text(sv(format!(
                    "{} from the BIOS now. In the BIOS: Tool › ASUS User Profile › Load from USB, choose this file, then save and exit.",
                    plural(w.differs_from_bios, "setting differs", "settings differ")
                )));
            }
            None => {
                ui.set_saved_title(sv(""));
                ui.set_saved_text(sv(""));
            }
        }
    }

    /// The data of one setting's row.
    fn setting_data(&mut self, it: &Item, query: &str, with_path: bool) -> SettingData {
        let k = self.idx.by_id[&it.id];
        let vis = self.d.vis[k];
        let locked = !self.editable(it);
        let readonly = locked || it.kind == "password";
        let value = self.values.numbers.get(&it.id).copied();
        let pending = self.pend(&it.id).cloned();
        let shown = match &pending {
            Some(PV::N(n)) => Some(*n),
            _ => value,
        };
        let opts = self.options_of(it);
        let is_choice = it.kind == "oneof" || it.kind == "check";
        let seg = is_choice && (2..=3).contains(&opts.len()) && opts.iter().all(|o| o.1.chars().count() <= 14) && opts.iter().any(|o| Some(o.0) == shown);
        let unit = unit_of(it);
        let is_default = it.default.is_none() || shown == it.default;
        let disabled = readonly || vis.greyed || (value.is_none() && it.kind != "string");
        let prompt = if it.unused_if_zero.is_some() { classify::shown_name(self.cat(), it, &|id| self.getv(id)) } else { prompt_of(it) };
        let (pre, hit, post) = match_parts(&prompt, query).unwrap_or((prompt.clone(), String::new(), String::new()));
        let help = if !norm(&it.help).is_empty() && norm(&it.help) != norm(&it.prompt) { it.help.clone() } else { String::new() };
        let text_value = || match &pending {
            Some(PV::T(t)) => t.clone(),
            _ => self.values.texts.get(&it.id).cloned().unwrap_or_default(),
        };
        let mut d = SettingData {
            id: sv(&it.id),
            pre: sv(pre),
            hit: sv(hit),
            post: sv(post),
            path: sv(if with_path { self.path_text(it) } else { String::new() }),
            help: sv(help),
            help_open: self.help_open.contains(&it.id),
            locked: readonly,
            unused: vis.unused,
            extra: it.never_shown,
            extra_tip: sv(if it.never_shown { self.never_shown_tip(it) } else { String::new() }),
            lock_tip: sv(if it.permanent { "Locked: the BIOS can change the CPU for good with this setting." } else if vis.unused { "An empty slot. The BIOS does not use it." } else if it.kind == "string" { "Text field without a numeric twin. Set in BIOS setup." } else { "Not stored in a .CMO. Set in BIOS setup." }),
            changed: !is_default && pending.is_none() && !vis.unused,
            changed_tip: sv(format!("BIOS default: {}", label_of(it, it.default))),
            pending: pending.is_some(),
            greyed: vis.greyed,
            disabled,
            unit: sv(unit),
            ..Default::default()
        };
        if it.kind == "string" && readonly {
            d.ctl = sv("textro");
            d.value = sv(self.values.texts.get(&it.id).cloned().unwrap_or_default());
        } else if it.kind == "string" {
            d.ctl = sv("text");
            d.value = sv(text_value());
        } else if value.is_none() {
            d.ctl = sv("unread");
            d.value = sv("not readable");
        } else if seg {
            d.ctl = sv("seg");
            // The label too: a row too narrow for the segments shows the choice as a list (setting.slint).
            d.value = sv(label_of(it, shown));
            d.options = model(opts.iter().map(|o| sv(&o.1)).collect());
            d.selected = opts.iter().position(|o| Some(o.0) == shown).map(|p| p as i32).unwrap_or(-1);
            self.choice_values.insert(it.id.clone(), opts.iter().map(|o| o.0).collect());
        } else if is_choice {
            d.ctl = sv("select");
            let mut list: Vec<(u64, String)> = vec![];
            if let Some(s) = shown
                && !opts.iter().any(|o| o.0 == s)
            {
                list.push((s, label_of(it, Some(s))));
            }
            list.extend(opts.iter().cloned());
            d.options = model(list.iter().map(|o| sv(&o.1)).collect());
            d.selected = list.iter().position(|o| Some(o.0) == shown).map(|p| p as i32).unwrap_or(-1);
            d.value = sv(label_of(it, shown));
            self.choice_values.insert(it.id.clone(), list.iter().map(|o| o.0).collect());
        } else if it.kind == "numeric" {
            d.ctl = sv("num");
            d.value = sv(shown.map(|v| v.to_string()).unwrap_or_default());
        } else {
            d.ctl = sv("other");
            d.value = sv(&it.kind);
        }
        // One line, always there: an input error, else the value a pending change replaces, else what the BIOS greys
        // out, else the numeric range or the value in W/A.
        if let Some(e) = self.errors.get(&it.id) {
            d.hint = sv(e);
            d.hint_kind = sv("err");
        } else if pending.is_some() {
            let was = if it.kind == "string" { self.values.texts.get(&it.id).cloned().unwrap_or_else(|| "–".into()) } else { label_of(it, value) };
            d.hint = sv(format!("was {was} · not saved"));
            d.hint_kind = sv("pend");
            d.hint_tip = sv(format!("Current: {was}. Written with the next .CMO."));
        } else if vis.greyed && !readonly {
            d.hint = sv("greyed out");
            d.hint_tip = sv("Greyed out by BIOS setup rules.");
        } else if it.kind == "numeric" && value.is_some() {
            d.hint = sv(if unit == "mW" || unit == "mA" {
                fmt_num(it, shown.unwrap_or(0))
            } else {
                match it.max {
                    Some(max) if max < 4_000_000_000 => {
                        let step = it.step.unwrap_or(0);
                        format!("{} – {}{}", thousands(it.min.unwrap_or(0)), thousands(max), if step > 1 { format!(", step {step}") } else { String::new() })
                    }
                    _ => String::new(),
                }
            });
        }
        d.undo = pending.is_some();
        d.reset = pending.is_none() && !is_default && !disabled;
        d.reset_tip = sv(format!("Default: {}", label_of(it, it.default)));
        d
    }

    fn render_search(&mut self, ui: &AppWindow) {
        let q = self.query.trim().to_lowercase();
        let cat = self.cat.take().expect("catalogue");
        let mut hits: Vec<&Item> = cat
            .items
            .iter()
            .enumerate()
            .filter(|(k, i)| self.listed(*k) && (i.prompt.to_lowercase().contains(&q) || i.help.to_lowercase().contains(&q)))
            .map(|(_, i)| i)
            .collect();
        // Matches in the name first (by where they start), then those only in the help.
        let pos = |i: &Item| i.prompt.to_lowercase().find(&q).unwrap_or(usize::MAX);
        self.cat = Some(cat.clone());
        hits.sort_by_key(|i| (!self.editable(i), pos(i)));
        hits.truncate(200);
        let n = hits.len();
        let query = self.query.trim().to_string();
        let rows: Vec<SettingData> = hits.into_iter().map(|i| self.setting_data(i, &query, true)).collect();
        sync(&self.m.settings, rows);
        ui.set_search_sub(sv(format!("{n}{} settings match “{query}”", if n == 200 { "+" } else { "" })));
        ui.set_empty_text(sv(if n == 0 { "No setting matches." } else { "" }));
    }

    fn render_form(&mut self, ui: &AppWindow) {
        let View::Form(fid) = self.view.clone() else { return };
        if !self.idx.forms.contains_key(&fid) {
            return;
        }
        let crumbs: Vec<Crumb> = self.crumbs(&fid).iter().map(|c| Crumb { key: sv(format!("form:{c}")), title: sv(self.form_title(c)) }).collect();
        sync(&self.m.crumbs, crumbs);
        let title = self.form_title(&fid);
        ui.set_form_title(sv(&title));
        let note = root_note(&fid);
        ui.set_form_sub(sv(format!("{}{} settings.", if note.is_empty() { String::new() } else { format!("{note} ") }, self.count_shown(&fid)) + &self.extra_text(&fid)));
        ui.set_pinned(self.cards.contains(&format!("form:{fid}")));
        ui.set_filter(self.filter);
        let kids = self.child_forms(&fid);
        let subs: Vec<SubForm> = kids
            .iter()
            .map(|k| {
                let p = self.pending_under(k);
                SubForm { key: sv(format!("form:{k}")), title: sv(self.form_title(k)), count: sv(format!("{} settings", self.count_shown(k))), pend: sv(if p > 0 { format!("{p} changing") } else { String::new() }), extra: self.page_never_shown(k) }
            })
            .collect();
        sync(&self.m.subforms, subs);
        // AMD Overclocking's per-core Curve Optimizer as one number per core.
        let (signs, mags) = self.per_core(&fid);
        let any_shown = signs.iter().chain(mags.iter()).any(|i| !self.vis(&i.id).hidden);
        let percore = !signs.is_empty() && (self.show_hidden || any_shown);
        ui.set_percore(percore);
        let ai = self.co_of("VARSTORE_OCMR_SETTINGS_NAME");
        ui.set_co_ai(ai.is_some());
        if percore {
            let cores: Vec<CoreData> = (0..signs.len().min(mags.len()))
                .map(|k| {
                    let v = self.core_signed(&signs, &mags, k);
                    CoreData {
                        k: k as i32,
                        value: sv(v.map(signed_ascii).unwrap_or_default()),
                        r#ref: sv(ai.as_ref().and_then(|a| a.1.get(k).copied().flatten()).map(signed_ascii).unwrap_or_default()),
                        err: sv(self.core_errors.get(&k).cloned().unwrap_or_default()),
                        pending: self.is_pending(&signs[k].id) || self.is_pending(&mags[k].id),
                    }
                })
                .collect();
            sync(&self.m.cores, cores);
        }
        let filter = self.filter;
        let rows: Vec<usize> = self
            .shown_items(&fid)
            .into_iter()
            .filter(|&k| {
                let i = &self.cat().items[k];
                if i.id.starts_with("aod/percore-") {
                    return false;
                }
                match filter {
                    0 => true,
                    2 => self.is_pending(&i.id),
                    _ => i.default.is_some() && self.getv(&i.id).is_some() && self.getv(&i.id) != i.default,
                }
            })
            .collect();
        let cat = self.cat.clone().expect("catalogue");
        let data: Vec<SettingData> = rows.iter().map(|&k| self.setting_data(&cat.items[k], "", false)).collect();
        let empty = if !data.is_empty() || (!kids.is_empty() && filter == 0) {
            ""
        } else if filter == 0 {
            "No settings on this page."
        } else if filter == 2 {
            "No changes on this page."
        } else {
            "Everything on this page is at its BIOS default."
        };
        sync(&self.m.settings, data);
        ui.set_empty_text(sv(empty));
    }

    // ---- overview cards

    fn card_of(&self, id: &str) -> CardData {
        let mut c = CardData { id: sv(id), has_head: true, ..Default::default() };
        let kv = |k: &str, v: String| KV { k: sv(k), v: sv(v), ..Default::default() };
        let seg = |t: &str, b: bool| FootSeg { t: sv(t), b };
        let live = self.live.as_ref().filter(|l| ok_live(l));
        match id {
            "bios" => {
                let newer = self.asus_newest.as_ref().and_then(|n| n.as_ref()).filter(|n| n.version.parse::<f64>().unwrap_or(0.0) > self.info.system.bios.parse::<f64>().unwrap_or(0.0));
                c.icon = sv(ICON_CHIP);
                c.title = sv("BIOS");
                c.label = sv("Installed");
                c.big = sv(if self.info.system.bios.is_empty() { "–" } else { &self.info.system.bios });
                c.unit = sv(bios_date(&self.info.system.bios_date));
                let mut seed_kv = kv("Values from", self.seed.as_ref().map(|s| s.label.clone()).unwrap_or_else(|| "–".into()));
                seed_kv.tip = sv(self.seed.as_ref().and_then(|s| s.path.clone()).unwrap_or_default());
                c.rows = model(vec![
                    seed_kv,
                    kv("Profiles go to", self.info.drive.as_ref().map(|d| format!("{d}\\")).unwrap_or_else(|| "no drive set".into())),
                    kv("Catalogue", format!("{} · {}", if self.info.catalogue_bios.is_empty() { "–" } else { &self.info.catalogue_bios }, if self.info.catalogue_source == "built in" { "built in" } else { "imported" })),
                ]);
                c.foot = model(match &self.asus_newest {
                    None => vec![seg("ASUS list: reading", false)],
                    Some(None) => vec![seg("ASUS list not readable", false)],
                    Some(Some(n)) if newer.is_some() => vec![seg("Newer: ", false), seg(&n.version, true), seg(if n.release { "" } else { " beta" }, false)],
                    Some(Some(n)) => vec![seg("Newest on ASUS: ", false), seg(&n.version, true)],
                });
                if newer.is_some() {
                    c.act_label = sv("Update");
                }
            }
            "cpu" => {
                c.icon = sv(ICON_MONITOR);
                c.title = sv("CPU");
                c.src = sv("Windows");
                c.src_tip = sv("Windows performance counters: RAPL energy, actual frequency. 1 s interval.");
                c.label = sv("CPU power");
                c.big = sv(format!("{} W", live.and_then(|l| l.package_w).map(|w| fixed(w, 1)).unwrap_or_else(|| "–".into())));
                c.unit = sv("package");
                let cores_w = live.map(|l| l.core_w.iter().map(|w| w.unwrap_or(0.0)).sum::<f64>());
                let fast = live.and_then(busiest);
                let mut lim = kv(
                    "Limit",
                    match live.and_then(|l| l.perf_limit_pct) {
                        None => "–".into(),
                        Some(p) if p >= 100.0 => "none".into(),
                        Some(p) => format!("{} %", fixed(p, 0)),
                    },
                );
                lim.tip = sv("% Performance Limit. Below 100: clocks held by a power, thermal or current limit.");
                c.rows = model(vec![
                    kv("Cores", cores_w.map(|w| format!("{} W", fixed(w, 1))).unwrap_or_else(|| "–".into())),
                    kv("Fastest", fast.map(|(k, m)| format!("{} GHz · core {k}", fixed(m / 1000.0, 2))).unwrap_or_else(|| "–".into())),
                    kv("Load", live.and_then(|l| l.utility_pct).map(|u| format!("{} %", fixed(u, 1))).unwrap_or_else(|| "–".into())),
                    lim,
                ]);
                c.foot = model(vec![
                    seg("Peak ", false),
                    seg(&self.peak.map(|p| format!("{} W", fixed(p.w, 1))).unwrap_or_else(|| "–".into()), true),
                    seg(" · ", false),
                    seg(&self.peak.filter(|p| p.mhz > 0.0).map(|p| format!("{} GHz", fixed(p.mhz / 1000.0, 2))).unwrap_or_else(|| "–".into()), true),
                ]);
                c.act_label = sv("Reset");
            }
            "pbo" => {
                let pbo = self.fact("Precision Boost Overdrive");
                let lim = [self.fact("PPT Limit [mW]"), self.fact("TDC Limit [mA]"), self.fact("EDC Limit [mA]")];
                let sc = self.fact("Precision Boost Overdrive Scalar");
                let th = self.fact("Platform Thermal Throttle Limit");
                let thc = self.aod("Platform Thermal Throttle Ctrl").and_then(|i| self.getv(&i.id));
                let mut rows = if lim.iter().all(|f| f.0 == lim[0].0) {
                    vec![KV { k: sv("PPT · TDC · EDC"), v: sv(&lim[0].0), pend: lim.iter().any(|f| f.1), ..Default::default() }]
                } else {
                    ["PPT", "TDC", "EDC"].iter().zip(lim.iter()).map(|(k, f)| KV { k: sv(k), v: sv(&f.0), pend: f.1, ..Default::default() }).collect()
                };
                let bo = self.boost_override();
                rows.push(KV { k: sv("Scalar"), v: sv(&sc.0), pend: sc.1, ..Default::default() });
                rows.push(KV {
                    k: sv("Thermal limit"),
                    v: sv(if thc == Some(0) { "Auto".to_string() } else { format!("{}{}", th.0, if thc == Some(1) { " °C" } else { "" }) }),
                    pend: th.1,
                    ..Default::default()
                });
                rows.push(kv("Boost override", format!("{} MHz", signed(bo))));
                c.icon = sv(ICON_BOLT);
                c.title = sv("PBO");
                c.has_open = true;
                c.label = sv("Precision Boost Overdrive");
                c.big = sv(&pbo.0);
                c.pend = pbo.1;
                c.rows = model(rows);
                c.foot = model(match self.rated_boost() {
                    Some(r) => vec![seg("Max boost ", false), seg(&format!("{} GHz", fixed((r as i64 + bo) as f64 / 1000.0, 2)), true), seg(&format!(" · rated {}", fixed(r as f64 / 1000.0, 2)), false)],
                    None => vec![seg("Boost override ", false), seg(&format!("{} MHz", signed(bo)), true)],
                });
            }
            "co" => {
                let aod = self.co_of("AodSetupRpl");
                let ai = self.co_of("VARSTORE_OCMR_SETTINGS_NAME");
                let used = aod.clone().map(|a| (a, "AMD Overclocking")).or(ai.clone().map(|a| (a, "Ai Tweaker")));
                c.icon = sv(ICON_SLIDERS);
                c.title = sv("CURVE OPTIMIZER");
                c.src = sv("stored in the BIOS");
                c.has_open = true;
                c.label = sv("Active");
                match used {
                    None => {
                        c.big = sv("Disabled");
                        c.foot = model(vec![seg("AMD Overclocking and Ai Tweaker: Disabled", false)]);
                    }
                    Some(((_, vals, label), src)) => {
                        let vs: Vec<i64> = vals.iter().flatten().copied().collect();
                        let max = vs.iter().map(|v| v.abs()).max().unwrap_or(0).max(30) as f32;
                        let per = vals.len().div_ceil(2);
                        let bars = |r: std::ops::Range<usize>| -> Vec<Bar> {
                            r.map(|k| match vals.get(k).copied().flatten() {
                                Some(v) => Bar { k: k as i32, v: sv(signed_ascii(v)), frac: v as f32 / max },
                                None => Bar { k: k as i32, v: sv("?"), frac: 0.0 },
                            })
                            .collect()
                        };
                        c.big = sv(&label);
                        c.unit = sv(src);
                        c.co = true;
                        c.co_wide = self.cols > 1;
                        c.ccd0 = model(bars(0..per));
                        c.ccd1 = model(bars(per..vals.len()));
                        let co_fields = ["AodCurveOptimizer".to_string(), "AodAllCoreCurveOptimizerSign".into(), "AodAllCoreCurveOptimizerMagnitude".into()]
                            .into_iter()
                            .chain((0..16).flat_map(|k| [format!("AodPerCoreCurveOptimizerSign[{k}]"), format!("AodPerCoreCurveOptimizerMagnitude[{k}]")]));
                        c.co_pend = co_fields.into_iter().any(|f| self.field("AodSetupRpl", &f).is_some_and(|i| self.is_pending(&i.id)));
                        let wide = self.cols > 1;
                        // Math.round of the web UI: halves go up (-22.5 -> -22).
                        let mean = if vs.is_empty() { 0 } else { (vs.iter().sum::<i64>() as f64 / vs.len() as f64 + 0.5).floor() as i64 };
                        let mut foot = vec![
                            seg("mean ", false),
                            seg(&signed(mean), true),
                            seg(" · range ", false),
                            seg(&format!("{}…{}", signed(*vs.iter().min().unwrap_or(&0)), signed(*vs.iter().max().unwrap_or(&0))), true),
                        ];
                        if src == "AMD Overclocking" {
                            if ai.is_some() {
                                foot.push(seg(&format!(" · Ai Tweaker {}", if wide { "Curve Optimizer " } else { "" }), false));
                                foot.push(seg("overridden", true));
                            }
                        } else {
                            foot.push(seg(if wide { " · AMD Overclocking Curve Optimizer: " } else { " · AMD OC: " }, false));
                            foot.push(seg("Disabled", true));
                        }
                        c.foot = model(foot);
                    }
                }
            }
            "memory" => {
                let sp = self.fact("Memory Target Speed");
                let vdd = [self.fact("DIMM VDD Adjust"), self.fact("DIMM VDDQ Adjust")];
                let tuner = self.field("VARSTORE_OCMR_SETTINGS_NAME", "AiOcTuner");
                let mv = |t: &str| {
                    if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit() || c == ',') {
                        let n: f64 = t.replace(',', "").parse().unwrap_or(0.0);
                        fixed(n / 1000.0, 3)
                    } else {
                        t.to_string()
                    }
                };
                let mut rows: Vec<KV> = [("Infinity Fabric Frequency and Dividers", "FCLK"), ("UCLK DIV1 MODE", "UCLK")]
                    .iter()
                    .map(|(p, k)| {
                        let f = self.fact(p);
                        KV { k: sv(k), v: sv(f.0), pend: f.1, ..Default::default() }
                    })
                    .collect();
                rows.push(KV { k: sv("VDD · VDDQ"), v: sv(format!("{} · {} V", mv(&vdd[0].0), mv(&vdd[1].0))), pend: vdd[0].1 || vdd[1].1, ..Default::default() });
                rows.push(KV { k: sv("Timings"), v: sv(["Tcl", "Trcd Rd", "Trp", "Tras"].iter().map(|p| self.fact(p).0).collect::<Vec<_>>().join("-")), mono: true, ..Default::default() });
                c.icon = sv(ICON_MEMORY);
                c.title = sv("MEMORY");
                c.has_open = true;
                c.label = sv("Memory speed");
                c.big = sv(sp.0.trim_end_matches(" MTs"));
                c.unit = sv(if sp.0.ends_with(" MTs") && sp.0.trim_end_matches(" MTs").chars().all(|c| c.is_ascii_digit()) { "MT/s" } else { "" });
                c.pend = sp.1;
                c.rows = model(rows);
                c.foot = model(vec![seg(&tuner.map(|t| label_of(t, self.getv(&t.id))).unwrap_or_else(|| "–".into()), true), seg(" · Ai Tweaker", false)]);
            }
            "snapshots" => {
                let last = self.snaps.as_ref().and_then(|s| s.first());
                c.icon = sv(ICON_HISTORY);
                c.title = sv("SNAPSHOTS");
                c.has_open = true;
                c.label = sv("Last snapshot");
                c.big = sv(last.map(|s| fmt_ago(s.time, (self.now)())).unwrap_or_else(|| "None".into()));
                c.cap = sv(last.map(|s| cap1(&s.reason)).unwrap_or_default());
                if let Some(s) = last {
                    c.rows = model(vec![kv("Taken", fmt_time(s.time)), kv("Kept", self.snaps.as_ref().map(|s| s.len()).unwrap_or(0).to_string())]);
                }
                match &self.last_diff {
                    Some((_, n)) => {
                        c.foot = model(vec![seg(&n.to_string(), true), seg(" differ from now", false)]);
                        c.act_label = sv("Compare");
                    }
                    None => {
                        c.foot = model(vec![seg("No snapshot to compare.", false)]);
                        c.act_label = sv("Take a snapshot");
                    }
                }
            }
            "profiles" => {
                let ps = self.profiles.clone().unwrap_or_default();
                let act = self.seed.as_ref().filter(|s| s.kind == "cmo").and_then(|s| ps.iter().find(|p| Some(&p.path) == s.path.as_ref()));
                let head = act.or(ps.first());
                let matched = ps.iter().find(|p| p.differs_from_bios == Some(0));
                let drive = self.info.drive.clone().unwrap_or_else(|| "the drive".into());
                c.icon = sv(ICON_BOOKMARK);
                c.title = sv("PROFILES");
                c.has_open = true;
                c.label = sv(if head.is_some() { if act.is_some() { "Active" } else { "Newest" } } else { "Profiles" });
                c.big = sv(head.map(|h| format!("{}.CMO", h.name)).unwrap_or_else(|| "None".into()));
                c.cap = sv(match head {
                    Some(h) => format!("{} · {}", if h.place == "drive" { drive.clone() } else { "BiosTunerData".into() }, fmt_time(h.modified)),
                    None => format!("No .CMO files on {drive}."),
                });
                if let Some(h) = head {
                    let rest: Vec<&ProfileFile> = ps.iter().filter(|p| p.path != h.path).collect();
                    let n = self.fit_lines(true);
                    let (shown, more) = if rest.len() <= n { (rest.clone(), 0) } else { (rest[..n.saturating_sub(1)].to_vec(), rest.len() - n.saturating_sub(1)) };
                    c.list = model(
                        shown
                            .iter()
                            .map(|p| KV {
                                k: sv(&p.name),
                                v: sv(format!("{} · {}", if p.place == "drive" { drive.clone() } else { "saved".into() }, fmt_day(p.modified))),
                                tip: sv(format!("Start from {}.CMO", p.name)),
                                ..Default::default()
                            })
                            .collect(),
                    );
                    c.more = more as i32;
                }
                c.dot = sv(if matched.is_some() { "ok" } else { "warn" });
                c.foot = model(match matched {
                    Some(m) => vec![seg("BIOS = ", false), seg(&format!("{}.CMO", m.name), true)],
                    None => vec![seg("BIOS matches no profile", false)],
                });
                c.act_icon = sv(ICON_RESTART);
                c.act_tip = sv(format!("Read {drive} again"));
                c.act_busy = self.profiles_reading;
            }
            _ => {
                let Some(fid) = id.strip_prefix("form:") else { return c };
                let rows = self.pinned_rows(fid);
                let n = self.fit_lines(false);
                let (shown, more) = if rows.len() <= n { (rows.clone(), 0) } else { (rows[..n.saturating_sub(1)].to_vec(), rows.len() - n.saturating_sub(1)) };
                let nd = self.not_default(fid);
                c.icon = sv(ICON_PINNED);
                c.title = sv(self.form_title(fid).to_uppercase());
                c.has_open = true;
                c.label = sv("Not default");
                c.big = sv(nd.to_string());
                c.unit = sv(format!("of {}", self.count_shown(fid)));
                c.list = model(
                    shown
                        .iter()
                        .map(|&k| {
                            let it = &self.cat().items[k];
                            let v = if it.kind == "string" { self.values.texts.get(&it.id).cloned().unwrap_or_default() } else { label_of(it, self.getv(&it.id)) };
                            KV { k: sv(prompt_of(it)), v: sv(v), tip: sv(prompt_of(it)), ..Default::default() }
                        })
                        .collect(),
                );
                c.more = more as i32;
                c.foot = model(vec![seg(&nd.to_string(), true), seg(" not default · ", false), seg(&self.pending_under(fid).to_string(), true), seg(" changing", false)]);
            }
        }
        c
    }

    /// A pinned page: its settings with changes first, then those not at their default, then the rest.
    fn pinned_rows(&self, fid: &str) -> Vec<usize> {
        let rank = |k: usize| {
            let i = &self.cat().items[k];
            if self.is_pending(&i.id) {
                0
            } else if i.default.is_some() && self.getv(&i.id).is_some() && self.getv(&i.id) != i.default {
                1
            } else {
                2
            }
        };
        let mut v: Vec<(usize, usize, usize)> = self
            .shown_items(fid)
            .into_iter()
            .filter(|&k| {
                let i = &self.cat().items[k];
                i.kind != "string" || self.values.texts.contains_key(&i.id)
            })
            .enumerate()
            .map(|(n, k)| (rank(k), n, k))
            .collect();
        v.sort();
        v.into_iter().map(|x| x.2).collect()
    }

    fn not_default(&self, fid: &str) -> usize {
        self.items_under(fid)
            .into_iter()
            .filter(|&k| {
                let i = &self.cat().items[k];
                !self.d.vis[k].hidden && i.default.is_some() && self.getv(&i.id).is_some() && self.getv(&i.id) != i.default
            })
            .count()
    }

    /// Whether a card has a fixed number of lines (the row height comes from these).
    fn fixed_card(id: &str) -> bool {
        !(id == "profiles" || id.starts_with("form:"))
    }

    /// The height a card needs (the numbers of ui/card.slint).
    fn natural_h(&self, c: &CardData) -> f32 {
        let head = if c.has_head { BLOCK + LBL_H + BIG_H + if c.cap.is_empty() { 0.0 } else { LBL_H } } else { 0.0 };
        let n = c.rows.row_count() as f32;
        let rows = if n > 0.0 { n * ROW_H + (n - 1.0) * ROW_GAP } else { 0.0 };
        let co = if c.co { if c.co_wide { 52.0 } else { 110.0 } } else { 0.0 };
        let group = rows + co + if n > 0.0 && c.co { BLOCK } else { 0.0 };
        1.0 + PAD_T + TITLE_H + head + BLOCK + group + BLOCK + FOOT_H + 1.0
    }

    /// List rows that fit in a list card of the current row height.
    fn fit_lines(&self, cap: bool) -> usize {
        if self.row_h <= 0.0 {
            return 4;
        }
        let avail = self.row_h - (1.0 + PAD_T + TITLE_H) - (BLOCK + LBL_H + BIG_H + if cap { LBL_H } else { 0.0 }) - FOOT_H - 1.0 - 2.0 * BLOCK;
        (((avail + ROW_GAP) / (ROW_H + ROW_GAP)).floor() as usize).max(1)
    }

    fn render_overview(&mut self, ui: &AppWindow) {
        ui.set_ov_sub(sv(format!("{} {}", self.info.system.vendor, self.info.system.board)));
        ui.set_banner_warn(sv(if self.info.bios_matches { String::new() } else { format!("BIOS {} installed, catalogue {}. .CMO writing disabled.", self.info.system.bios, self.info.catalogue_bios) }));
        ui.set_banner_bad(sv(self.info.nvram_error.as_ref().map(|e| format!("Firmware variables not readable: {e}")).unwrap_or_default()));
        ui.set_guide_shown(!self.guide_hidden);
        ui.set_notice(self.notice().map(|(_, n)| n).unwrap_or_default());
        let lay = self.lay();
        let valid: Vec<String> = self
            .cards
            .iter()
            .filter(|id| (CARDS.iter().any(|c| c.0 == id.as_str()) || id.strip_prefix("form:").is_some_and(|f| self.idx.forms.contains_key(f))) && lay.contains_key(*id))
            .cloned()
            .collect();
        // Row height: the tallest natural height among the cards with a fixed number of lines.
        let mut data: Vec<CardData> = valid.iter().map(|id| self.card_of(id)).collect();
        let row_h = data.iter().filter(|c| Self::fixed_card(&c.id)).map(|c| self.natural_h(c)).fold(0.0f32, f32::max);
        let row_h = if row_h > 0.0 { row_h.ceil() } else { 300.0 };
        if (row_h - self.row_h).abs() > 0.1 {
            self.row_h = row_h;
            // The list cards cut their rows to the new height.
            data = valid.iter().map(|id| self.card_of(id)).collect();
        }
        if self.grid_w <= 0.0 {
            return;
        }
        let cw = self.col_w();
        let rows = layout::rows_of(&lay);
        let dragging = self.drag.as_ref().filter(|d| d.active).cloned();
        for c in data.iter_mut() {
            let (r, col) = lay[c.id.as_str()];
            let span = if layout::is_wide(&c.id) && self.cols > 1 { 2.0 } else { 1.0 };
            c.x = col as f32 * (cw + GAP);
            c.y = r as f32 * (self.row_h + GAP);
            c.w = cw * span + GAP * (span - 1.0);
            c.h = self.row_h;
        }
        let profile_rows: Vec<String> = {
            let ps = self.profiles.clone().unwrap_or_default();
            let act = self.seed.as_ref().filter(|s| s.kind == "cmo").and_then(|s| ps.iter().find(|p| Some(&p.path) == s.path.as_ref()).map(|p| p.path.clone()));
            let head = act.or(ps.first().map(|p| p.path.clone()));
            ps.iter().filter(|p| Some(&p.path) != head.as_ref()).map(|p| p.path.clone()).collect()
        };
        self.profile_rows = profile_rows;
        let mut grid_rows = rows;
        let mut slots = vec![];
        let mut ghost = None;
        if let Some(d) = &dragging {
            // Empty cells shown as slots while a card is moved: every free cell of the rows in use and of one new row.
            let rest: Layout = lay.iter().filter(|(id, _)| **id != d.id).map(|(k, v)| (k.clone(), *v)).collect();
            let occ = layout::occupancy(&rest, self.cols);
            let (r0, c0) = lay.get(&d.id).copied().unwrap_or((usize::MAX, 0));
            let w = if layout::is_wide(&d.id) && self.cols > 1 { 2 } else { 1 };
            for r in 0..=rows {
                for col in 0..self.cols {
                    if !occ.contains_key(&(r, col)) {
                        slots.push(Slot {
                            x: col as f32 * (cw + GAP),
                            y: r as f32 * (self.row_h + GAP),
                            w: cw,
                            h: self.row_h,
                            origin: r == r0 && col >= c0 && col < c0 + w,
                            fresh: r == rows,
                        });
                    }
                }
            }
            grid_rows = rows + 1;
            if let Some(c) = data.iter_mut().find(|c| c.id.as_str() == d.id) {
                let mut g = c.clone();
                g.x = d.ghost.0;
                g.y = d.ghost.1;
                g.lifted = true;
                ghost = Some(g);
            }
            match d.drop {
                Some((r, col)) => {
                    let col = col.min(self.cols - w);
                    ui.set_target(Slot { x: col as f32 * (cw + GAP), y: r as f32 * (self.row_h + GAP), w: cw * w as f32 + GAP * (w as f32 - 1.0), h: self.row_h, origin: false, fresh: false });
                    ui.set_has_target(true);
                }
                None => ui.set_has_target(false),
            }
        } else {
            ui.set_has_target(false);
        }
        ui.set_dragging(dragging.is_some());
        match ghost {
            Some(g) => {
                ui.set_ghost(g);
                ui.set_has_ghost(true);
            }
            None => ui.set_has_ghost(false),
        }
        // The card being moved is drawn by the ghost; the card itself stays in its cell, invisible, so the handle
        // that holds the pointer stays where it is.
        if let Some(d) = &dragging {
            for c in data.iter_mut() {
                if c.id.as_str() == d.id {
                    c.lifted = true;
                }
            }
        }
        sync(&self.m.slots, slots);
        sync(&self.m.cards, data);
        ui.set_grid_h((grid_rows as f32 * (self.row_h + GAP) - GAP).max(0.0));
    }

    fn render_fw(&self, ui: &AppWindow) {
        let installed = self.info.system.bios.clone();
        let status = self.fw.status.as_ref();
        let drive = status.and_then(|s| s.as_ref().ok()).and_then(|s| s.drive.clone()).or(self.info.drive.clone());
        let drive_l = drive.clone().unwrap_or_else(|| "the drive".into());
        let vnum = |v: &str| v.parse::<f64>().unwrap_or(0.0);
        let mut f = FwData {
            installed: sv(&installed),
            board: sv(&self.info.system.board),
            drive: sv(&drive_l),
            has_drive: drive.is_some(),
            kv: model(vec![
                TwoCol { a: sv("Settings catalogues"), b: sv(self.info.catalogues.join(", ")) },
                TwoCol { a: sv("BitLocker"), b: sv(status.and_then(|s| s.as_ref().ok()).map(|s| s.bitlocker.clone()).unwrap_or_else(|| "–".into())) },
                TwoCol { a: sv("Drive for BIOS files"), b: sv(drive.clone().unwrap_or_else(|| "choose one in Settings".into())) },
            ]),
            put_path: sv(&self.fw.put_path),
            list_error: sv(&self.fw.list_error),
            loading: self.fw.releases.is_none(),
            ..Default::default()
        };
        match status {
            None => {
                f.state = sv("checking");
                f.state_text = sv("Reading the drive.");
            }
            Some(Err(e)) => {
                f.state = sv("error");
                f.state_text = sv(e);
            }
            Some(Ok(s)) if s.drive_error.is_some() => {
                f.state = sv("error");
                f.state_text = sv(s.drive_error.clone().unwrap_or_default());
            }
            Some(Ok(s)) if !s.on_drive.is_empty() => {
                f.state = sv("files");
                f.files = model(s.on_drive.iter().map(|(n, size)| FileRow { name: sv(n), size: sv(format!("{} MB", fixed(*size as f64 / 1048576.0, 1))) }).collect());
            }
            Some(Ok(_)) => {
                f.state = sv("none");
                f.state_text = sv(format!("Download and check a version below, then put it on {drive_l}."));
            }
        }
        if let Some(c) = &self.fw.checked {
            let ok = c.ok();
            f.checked = true;
            f.checked_ok = ok;
            f.checked_title = sv(format!("BIOS {} {}", c.version, if ok { "passed every check" } else { "did not pass the checks" }));
            let mut checks = vec![
                CheckRow { t: sv("SHA-256 matches ASUS’s"), ok: c.sha256_matches },
                CheckRow { t: sv("AMI signed capsule, sizes right"), ok: c.capsule_ok },
                CheckRow { t: sv(format!("for {} ({})", if c.board_in_capsule.is_empty() { "?" } else { &c.board_in_capsule }, c.project)), ok: c.board_matches },
            ];
            if !c.catalogue.is_empty() {
                checks.push(CheckRow { t: sv(format!("Settings catalogue: {}", c.catalogue)), ok: c.catalogue_ok });
            }
            f.checks = model(checks);
            f.sha = sv(&c.sha256);
            f.notes = model(c.notes.iter().map(sv).collect());
            f.can_put = self.fw.busy.is_empty() && drive.is_some();
        }
        if let Some(rs) = &self.fw.releases {
            if rs.len() > 6 {
                f.more_label = sv(if self.fw.show_all { "Show fewer".to_string() } else { format!("Show all {}", rs.len()) });
            }
            let pct = self.fw.progress.filter(|p| p.1 > 0).map(|p| (100.0 * p.0 as f64 / p.1 as f64).round());
            f.releases = model(
                rs.iter()
                    .enumerate()
                    .filter(|(k, r)| self.fw.show_all || *k < 6 || r.version == installed)
                    .map(|(_, r)| {
                        let cur = r.version == installed;
                        let mut chips = vec![];
                        if cur {
                            chips.push(ChipData { t: sv("installed"), kind: sv("info"), tip: sv("") });
                        }
                        if !r.release {
                            chips.push(ChipData { t: sv("beta"), kind: sv("warn"), tip: sv("ASUS beta.") });
                        }
                        if self.info.catalogues.contains(&r.version) {
                            chips.push(ChipData { t: sv("catalogue ready"), kind: sv("ok"), tip: sv("BiosTuner has the settings catalogue of this version") });
                        } else if vnum(&r.version) > vnum(&installed) {
                            chips.push(ChipData { t: sv("no catalogue yet"), kind: sv(""), tip: sv("No catalogue for this version: .CMO writing disabled after the update.") });
                        }
                        if vnum(&r.version) < vnum(&installed) {
                            chips.push(ChipData { t: sv("older"), kind: sv(""), tip: sv("") });
                        }
                        let busy = self.fw.busy == r.version;
                        ReleaseRow {
                            version: sv(&r.version),
                            date: sv(r.date.replace('/', "-")),
                            chips: model(chips),
                            size: sv(&r.size),
                            desc: sv(&r.description),
                            desc_open: self.fw.desc_open.contains(&r.version),
                            busy,
                            pct: sv(match pct {
                                Some(p) if busy => format!("{p} %"),
                                _ => "Downloading…".into(),
                            }),
                            frac: if busy { pct.map(|p| p as f32 / 100.0).unwrap_or(0.05) } else { 0.0 },
                            can: self.fw.busy.is_empty() && !cur,
                            btn: sv(if cur { "Installed" } else { "Download and check" }),
                        }
                    })
                    .collect(),
            );
        }
        ui.set_fw(f);
    }

    fn render_profiles(&self, ui: &AppWindow) {
        let drive = self.info.drive.clone();
        let dl = drive.clone().unwrap_or_else(|| "the drive".into());
        ui.set_profiles_sub(sv(format!(".CMO profiles on {dl} and in BiosTunerData\\profiles. Load: Tool › ASUS User Profile › Load from USB.")));
        ui.set_profiles_reading(self.profiles_reading);
        ui.set_drive_label(sv(drive.clone().unwrap_or_default()));
        ui.set_profiles_empty(sv(format!("No .CMO files on {dl} or in BiosTunerData\\profiles.")));
        let rows: Vec<ProfileRow> = self
            .profiles
            .clone()
            .unwrap_or_default()
            .iter()
            .map(|p| {
                let current = self.seed.as_ref().and_then(|s| s.path.as_ref()) == Some(&p.path);
                let mut sub = format!(
                    "{} · {} · {} KB",
                    if p.place == "drive" { format!("on {}", drive.clone().unwrap_or_default()) } else { "saved in BiosTunerData".into() },
                    fmt_time(p.modified),
                    fixed(p.size as f64 / 1024.0, 1)
                );
                if !p.readable {
                    sub += " · not readable";
                }
                if let Some(b) = &p.board
                    && b != "ROG-STRIX-X870-I-GAMING-WIFI"
                {
                    sub += &format!(" · saved on {b}");
                }
                let (check, can_check) = match &p.check {
                    Some(c) => (
                        ChipData {
                            t: sv(&c.summary),
                            kind: sv(match c.outcome.as_str() {
                                "loaded" => "ok",
                                "partly" => "warn",
                                _ => "",
                            }),
                            tip: sv(format!("The changes BiosTuner wrote into it on {}, compared with the BIOS now", fmt_time(c.written))),
                        },
                        !c.missing.is_empty() && c.outcome == "partly",
                    ),
                    None => (ChipData::default(), false),
                };
                ProfileRow { path: sv(&p.path), name: sv(&p.name), current, sub: sv(sub), can_start: p.readable && !current, check, can_check }
            })
            .collect();
        sync(&self.m.profiles, rows);
    }

    fn render_snaps(&self, ui: &AppWindow) {
        ui.set_snap_dir(sv(&self.info.snapshot_dir));
        let now = (self.now)();
        let rows: Vec<SnapRow> = self
            .snaps
            .clone()
            .unwrap_or_default()
            .iter()
            .map(|s| {
                let diff = self.snap_diff.get(&s.name);
                SnapRow {
                    name: sv(&s.name),
                    when: sv(format!("{}  ·  {}", fmt_time(s.time), fmt_ago(s.time, now))),
                    ago: sv(fmt_ago(s.time, now)),
                    sub: sv(format!("{} · BIOS {} · {} stores", s.reason, s.bios, s.stores.len())),
                    open: diff.is_some(),
                    diff: model(
                        diff.map(|d| {
                            d.iter()
                                .take(100)
                                .filter_map(|(id, a, b)| {
                                    let it = self.item(id)?;
                                    Some(DiffRow { name: sv(prompt_of(it)), path: sv(self.path_text(it)), from: sv(label_of(it, *a)), to: sv(label_of(it, *b)), locked: !self.editable(it) })
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                    ),
                }
            })
            .collect();
        sync(&self.m.snaps, rows);
    }

    fn render_settings(&mut self, ui: &AppWindow) {
        let cur = self.info.drive.clone();
        let list = self.drives.clone().unwrap_or_default();
        let mut opts: Vec<(Option<String>, String)> = vec![(None, "none".into())];
        if let Some(d) = &cur
            && !list.iter().any(|x| &x.letter == d)
        {
            opts.push((Some(d.clone()), format!("{d} (not present)")));
        }
        for d in &list {
            opts.push((
                Some(d.letter.clone()),
                format!(
                    "{}{} · {} · {}{}",
                    d.letter,
                    if d.label.is_empty() { String::new() } else { format!(" {}", d.label) },
                    if d.fs.is_empty() { "?" } else { &d.fs },
                    d.kind,
                    if d.size > 0 { format!(" · {} GB", fixed(d.size as f64 / 1e9, 1)) } else { String::new() }
                ),
            ));
        }
        let k = opts.iter().position(|o| o.0 == cur).unwrap_or(0);
        ui.set_drive_index(k as i32);
        ui.set_drive_current(sv(&opts[k].1));
        sync(&self.m.drives, opts.iter().map(|o| sv(&o.1)).collect());
        self.drive_values = opts.into_iter().map(|o| o.0).collect();
        ui.set_drive_warn(sv(match (&cur, cur.as_ref().and_then(|c| list.iter().find(|d| &d.letter == c))) {
            (Some(c), Some(d)) if d.fs != "FAT32" => format!("{c} is {}: the BIOS reads FAT32.", if d.fs.is_empty() { "unreadable" } else { &d.fs }),
            _ => String::new(),
        }));
        ui.set_snap_custom(self.info.snapshot_custom);
        ui.set_snap_dir(sv(&self.info.snapshot_dir));
        let cat = self.cat();
        ui.set_cat_line(sv(format!(
            "In use: BIOS {}, {}{}. {} settings in {} pages.",
            self.info.catalogue_bios,
            if self.info.catalogue_source == "built in" { "built in" } else { &self.info.catalogue_source },
            if self.info.catalogue_template { ", with a profile template" } else { ", no profile template" },
            cat.items.len(),
            cat.forms.len()
        )));
        ui.set_cat_avail(sv(match &self.catalogs {
            Some(l) if !l.is_empty() => format!("Available: {}", l.iter().map(|c| format!("BIOS {} ({})", c.bios, if c.source == "built in" { "built in" } else { "imported" })).collect::<Vec<_>>().join(", ")),
            _ => String::new(),
        }));
        ui.set_data_dir(sv(&self.info.data_dir));
        ui.set_guide_shown(!self.guide_hidden);
    }

    fn render_dialog(&self, ui: &AppWindow) {
        use crate::DialogData;
        let Some(d) = &self.dialog else {
            ui.set_has_dialog(false);
            return;
        };
        let drive = self.info.drive.clone().unwrap_or_else(|| "the drive".into());
        let mut x = DialogData::default();
        match d {
            Dialog::Save { name, replace } => {
                let n = self.pending.len();
                x.kind = sv("save");
                x.title = sv("Save as an ASUS profile");
                x.text = sv(format!(
                    "Every setting of {}{}, as a .CMO the BIOS loads in Tool › ASUS User Profile › Load from USB.",
                    self.seed.as_ref().map(|s| s.label.as_str()).unwrap_or(""),
                    if n > 0 { format!(", with your {}", plural(n, "change", "changes")) } else { String::new() }
                ));
                x.a = sv(name);
                x.b = sv(format!("{}\\{}.CMO, and a copy in BiosTunerData\\profiles", drive, if name.trim().is_empty() { "name" } else { name.trim() }));
                x.flag = *replace;
                x.ok = Self::name_ok(name) && self.busy.is_empty();
                let list: Vec<TwoCol> = self
                    .pending
                    .iter()
                    .take(8)
                    .filter_map(|(id, v)| {
                        let it = self.item(id)?;
                        let (from, to) = match v {
                            PV::N(t) => (label_of(it, self.values.numbers.get(id).copied()), label_of(it, Some(*t))),
                            PV::T(t) => (self.values.texts.get(id).cloned().unwrap_or_default(), t.clone()),
                        };
                        Some(TwoCol { a: sv(prompt_of(it)), b: sv(format!("{from} → {to}")) })
                    })
                    .collect();
                x.list = model(list);
                if n > 8 {
                    x.more = sv(format!("and {} more", n - 8));
                }
                let mut w = self.save_warnings();
                let rest = w.len().saturating_sub(5);
                w.truncate(5);
                if rest > 0 {
                    w.push(format!("And {rest} more like these."));
                }
                x.lines = model(w.iter().map(sv).collect());
            }
            Dialog::Seed => {
                x.kind = sv("seed");
                x.title = sv("Start from");
                if let Some(s) = &self.seed {
                    x.text = sv(format!(
                        "Source: {}.{}{}",
                        s.label,
                        if s.kind != "bios" { format!(" {} from the BIOS.", plural(s.differs_from_bios, "setting differs", "settings differ")) } else { String::new() },
                        if !s.board_matches { format!(" Saved on {}.", s.board.clone().unwrap_or_default()) } else { String::new() }
                    ));
                }
            }
            Dialog::Discard(_) => {
                x.kind = sv("discard");
                x.title = sv(format!("Discard {}?", plural(self.pending.len(), "change", "changes")));
                x.text = sv("Unsaved changes are dropped.");
            }
            Dialog::Restart(fw) => {
                x.kind = sv("restart");
                x.title = sv(if *fw { "Restart into the BIOS setup?" } else { "Restart now?" });
                x.text = sv(format!("Restarts now{}. Unsaved work in other programs is lost.", if *fw { " into BIOS setup" } else { "" }));
            }
            Dialog::AddCard => {
                x.kind = sv("addcard");
                x.title = sv("Add a card");
                x.lines = model(CARDS.iter().filter(|c| !self.cards.iter().any(|k| k == c.0)).map(|c| sv(c.1)).collect());
            }
            Dialog::CatImported(r) => {
                x.kind = sv("catimported");
                x.title = sv(format!("Catalogue for BIOS {} imported", r.bios));
                x.text = sv(format!(
                    "{} settings. Kept in {}.{}",
                    r.items,
                    r.path,
                    if r.for_this_bios { " It is for the installed BIOS; BiosTuner uses it after it starts again.".to_string() } else { format!(" BiosTuner uses it when BIOS {} is installed.", r.bios) }
                ));
                x.flag = r.for_this_bios;
            }
            Dialog::DelSnap(_) => {
                x.kind = sv("delsnap");
                x.title = sv("Delete this snapshot?");
                x.text = sv(format!("It is deleted from {}.", self.info.snapshot_dir));
            }
            Dialog::FwPut(c) => {
                let installed = &self.info.system.bios;
                let has_cat = self.info.catalogues.contains(&c.version);
                let bitlocker_on = matches!(&self.fw.status, Some(Ok(s)) if s.bitlocker.starts_with("on"));
                let mut lines = vec![
                    format!("BiosTuner takes a snapshot of the settings first, then copies {} to {}\\ and reads it back.", if c.cap_name.is_empty() { "the .CAP" } else { &c.cap_name }, drive),
                    format!(
                        "A BIOS update sets every setting back to its default: save a .CMO first (“Save”) and load it after the update in Tool › ASUS User Profile{}.",
                        if has_cat { "" } else { "; BiosTuner writes profiles for this version once it has its catalogue" }
                    ),
                    format!("Flashing changes what the TPM measures: Windows Hello may ask for the PIN to be set up again{}.", if bitlocker_on { "; BitLocker is on: suspend it first" } else { "" }),
                ];
                if c.version.parse::<f64>().unwrap_or(0.0) < installed.parse::<f64>().unwrap_or(0.0) {
                    lines.push(format!("This is older than the installed BIOS {installed}."));
                }
                x.kind = sv("fwput");
                x.title = sv(format!("Put BIOS {} on {}?", c.version, drive));
                x.lines = model(lines.into_iter().map(sv).collect());
                x.a = sv(format!("Put on {drive}"));
            }
            Dialog::Carried => {
                let Some(c) = self.seed.as_ref().and_then(|s| s.carry.clone()) else {
                    ui.set_has_dialog(false);
                    return;
                };
                x.kind = sv("carried");
                x.title = sv(format!("Settings of BIOS {} carried over to {}", c.from_bios, c.to_bios));
                x.text = sv(if c.carried.is_empty() {
                    format!("The snapshot holds no setting changed from the defaults of BIOS {} that BIOS {} has too.", c.from_bios, c.to_bios)
                } else {
                    format!(
                        "{} {} now the values to start from, on top of the BIOS as it is. Nothing is written until a profile is saved and loaded in the BIOS.",
                        plural(c.carried.len(), "setting", "settings"),
                        if c.carried.len() == 1 { "is" } else { "are" }
                    )
                });
                x.list = model(c.carried.iter().map(|(a, b)| TwoCol { a: sv(a), b: sv(b) }).collect());
                x.a = sv(if c.left.is_empty() { String::new() } else { format!("Not carried ({})", c.left.len()) });
                x.lines = model(c.left.iter().map(|(p, v, why)| sv(format!("{p} ({v}): {why}"))).collect());
            }
            Dialog::ProfileCheck(path) => {
                let Some((p, c)) = self.profiles.as_ref().and_then(|l| l.iter().find(|p| &p.path == path)).and_then(|p| Some((p, p.check.clone()?))) else {
                    ui.set_has_dialog(false);
                    return;
                };
                x.kind = sv("profcheck");
                x.title = sv(format!("Profile {}: {}", p.name, c.summary));
                x.text = sv(if c.missing.is_empty() {
                    format!("BiosTuner wrote it on {} for BIOS {}.", fmt_time(c.written), c.bios)
                } else {
                    format!(
                        "BiosTuner wrote it on {} for BIOS {}. The BIOS holds other values for these settings: the BIOS may have set them back, or another profile was loaded.",
                        fmt_time(c.written),
                        c.bios
                    )
                });
                x.list = model(c.missing.iter().map(|(a, to, now)| TwoCol { a: sv(a), b: sv(format!("{to} → now {now}")) }).collect());
            }
            Dialog::Error { title, text } => {
                x.kind = sv("error");
                x.title = sv(title);
                x.text = sv(text);
            }
        }
        ui.set_dialog(x);
        ui.set_has_dialog(true);
    }

    pub fn load_dialog(&mut self) {
        self.dialog = Some(Dialog::Seed);
    }

    pub fn delete_snap(&mut self, name: &str) {
        self.dialog = Some(Dialog::DelSnap(name.into()));
    }

    pub fn restart_dialog(&mut self, fw: bool) {
        self.dialog = Some(Dialog::Restart(fw));
    }

    pub fn set_show_hidden(&mut self, v: bool) {
        self.show_hidden = v;
    }

    pub fn set_filter(&mut self, v: i32) {
        self.filter = v;
    }

    pub fn fw_show_all(&mut self) {
        self.fw.show_all = !self.fw.show_all;
    }

    pub fn fw_not_now(&mut self) {
        self.fw.checked = None;
    }

    /// What the tests read back.
    pub fn pending_list(&self) -> Vec<(String, PV)> {
        self.pending.clone()
    }

    pub fn current_view(&self) -> View {
        self.view.clone()
    }

    pub fn dialog_kind(&self) -> Option<String> {
        self.dialog.as_ref().map(|d| format!("{d:?}").split(['{', '(', ' ']).next().unwrap_or("").to_string())
    }

    /// The pages of the catalogue (for the tests that open every page).
    pub fn form_ids(&self) -> Vec<String> {
        self.cat.as_ref().map(|c| c.forms.iter().map(|f| f.id.clone()).collect()).unwrap_or_default()
    }

    pub fn form_title_of(&self, fid: &str) -> String {
        self.form_title(fid)
    }

    pub fn show_error(&mut self, title: &str, text: &str) {
        self.error(title, text);
    }

    pub fn row_height(&self) -> f32 {
        self.row_h
    }

    pub fn columns(&self) -> usize {
        self.cols
    }

    pub fn drag_state(&self) -> String {
        format!("{:?} grid_w {} col_w {}", self.drag, self.grid_w, self.col_w())
    }

    pub fn layout_now(&self) -> Layout {
        self.lay()
    }
}

fn ok_live(l: &Live) -> bool {
    l.note.is_empty() && l.samples > 0
}

/// The fastest core: (core, MHz).
fn busiest(l: &Live) -> Option<(usize, f64)> {
    l.core_mhz.iter().enumerate().filter_map(|(k, m)| m.map(|m| (k, m))).fold(None, |b: Option<(usize, f64)>, (k, m)| match b {
        Some((_, bm)) if bm >= m => b,
        _ => Some((k, m)),
    })
}
