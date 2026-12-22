//! The window with the stand-in backend (src/mock.rs) on Slint's testing backend: the checks build/ui-shots.js made in
//! Chromium for the Tauri UI up to 0.10, written to fail at the first broken promise. Run: cargo test -p biostuner-desktop
//! --features mock --test ui

use std::sync::Arc;

use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use slint::{ComponentHandle, Model};

use biostuner_desktop::app::{App, PV, View, install, read_app, with_app};
use biostuner_desktop::mock::Mock;
use biostuner_desktop::{AppWindow, wire};

/// A window of `w` x 860 with the mock, loaded and laid out.
fn open(w: f32, mock: Mock) -> (AppWindow, Arc<Mock>) {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().unwrap();
    let mock = Arc::new(mock);
    let mut app = App::new(mock.clone(), &ui);
    app.sync = true;
    app.now = || 1797689136 + 33 * 3600;
    install(app);
    wire::wire(&ui);
    UI.with(|u| *u.borrow_mut() = Some(ui.as_weak()));
    ui.window().set_size(slint::LogicalSize::new(w, 860.0));
    ui.show().unwrap();
    with_app(|a| a.start());
    settle();
    (ui, mock)
}

/// Lets the window make its elements and run its change handlers (a new width reaches the program, which fills new
/// models) until quiet. Drawing makes the elements in the app; here a walk over the tree does.
fn settle() {
    UI.with(|u| {
        for _ in 0..6 {
            if let Some(ui) = u.borrow().as_ref().and_then(|w: &slint::Weak<AppWindow>| w.upgrade()) {
                let _ = ElementHandle::find_by_accessible_label(&ui, "\u{0}").count();
            }
            slint::platform::update_timers_and_animations();
            with_app(|_| {});
        }
    });
}

thread_local! {
    static UI: std::cell::RefCell<Option<slint::Weak<AppWindow>>> = const { std::cell::RefCell::new(None) };
}

fn one(ui: &AppWindow, label: &str) -> ElementHandle {
    let all: Vec<_> = ElementHandle::find_by_accessible_label(ui, label).collect();
    assert!(!all.is_empty(), "nothing labelled {label:?}");
    all.into_iter().next().unwrap()
}

fn shown(ui: &AppWindow, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(ui, label).next().is_some()
}

fn rect(e: &ElementHandle) -> (f32, f32, f32, f32) {
    let (p, s) = (e.absolute_position(), e.size());
    (p.x, p.y, s.width, s.height)
}

fn click(ui: &AppWindow, label: &str) {
    one(ui, label).invoke_accessible_default_action();
    settle();
}

#[test]
fn overview_cards_line_up() {
    let (ui, _) = open(1360.0, Mock::new());
    assert_eq!(read_app(|a| a.columns()), 3);
    let cards: Vec<(f32, f32, f32, f32)> = ["BIOS", "CPU", "PBO", "CURVE OPTIMIZER", "MEMORY", "SNAPSHOTS", "PROFILES"]
        .iter()
        .map(|t| {
            let c: Vec<_> = ElementHandle::find_by_accessible_label(&ui, t).filter(|e| e.accessible_role() == Some(AccessibleRole::Groupbox)).collect();
            assert_eq!(c.len(), 1, "card {t}");
            rect(&c[0])
        })
        .collect();
    // One row height for all; the cards of a row start at the same y; CO is two cells wide.
    let h = cards[0].3;
    assert!(cards.iter().all(|c| (c.3 - h).abs() < 0.5), "heights {cards:?}");
    assert!((cards[0].1 - cards[2].1).abs() < 0.5 && (cards[3].1 - cards[4].1).abs() < 0.5, "rows {cards:?}");
    assert!((cards[3].2 - (2.0 * cards[0].2 + 12.0)).abs() < 1.0, "CO width {cards:?}");
    // The values the cards show.
    for t in ["47.3 W", "1805", "Advanced", "Per Core", "6000", "oc200co.CMO", "33 h ago", "Disabled", "1817"] {
        assert!(shown(&ui, t), "{t}");
    }
    // Live readings do not change a card's size.
    with_app(|a| a.on_live(Mock::live()));
    settle();
    let again: Vec<_> = ElementHandle::find_by_accessible_label(&ui, "CPU").filter(|e| e.accessible_role() == Some(AccessibleRole::Groupbox)).collect();
    assert_eq!(rect(&again[0]), cards[1]);
}

#[test]
fn two_columns_and_a_pinned_page() {
    let (ui, mock) = open(1080.0, Mock::new());
    with_app(|a| a.toggle_changes());
    settle();
    with_app(|a| a.toggle_changes());
    settle();
    let cols = read_app(|a| a.columns());
    assert!(cols == 2 || cols == 3, "columns {cols}");
    with_app(|a| a.nav_go("form:setup/0x2714"));
    settle();
    click(&ui, "Pin to overview");
    assert!(mock.calls.lock().unwrap().overview.as_ref().is_some_and(|o| o["cards"].as_array().unwrap().iter().any(|c| c == "form:setup/0x2714")));
    with_app(|a| a.nav_go("overview"));
    settle();
    // The cards as the window has them (the pinned one is below the visible part of the page).
    let cards: Vec<_> = ui.get_cards().iter().collect();
    let pinned = cards.iter().find(|c| c.title == "AI TWEAKER").expect("the pinned page's card");
    assert!(cards.iter().all(|c| (c.h - pinned.h).abs() < 0.5), "one row height");
    assert!(pinned.list.row_count() > 0, "the page's settings are listed");
}

#[test]
fn title_bar_buttons() {
    let (ui, _) = open(1360.0, Mock::new());
    for w in [1080.0, 1360.0, 1920.0] {
        ui.window().set_size(slint::LogicalSize::new(w, 860.0));
        settle();
        let load = rect(&one(&ui, "Load (now: BIOS 1805)"));
        let save = rect(&one(&ui, "Save"));
        let search = rect(&one(&ui, "Search settings"));
        assert_eq!((load.2, load.3), (96.0, 24.0), "{w}: Load {load:?}");
        assert_eq!((save.2, save.3), (96.0, 24.0), "{w}: Save {save:?}");
        assert!(load.0 + 96.0 < save.0 + 0.5, "{w}: Load {load:?} Save {save:?}");
        assert!(load.0 - (search.0 + search.2) >= 11.5, "{w}: search {search:?} Load {load:?}");
        assert!(load.0 + load.2 <= w && save.0 + save.2 <= w, "{w}: inside the window: Load {load:?} Save {save:?}");
    }
}

#[test]
fn changing_and_saving_a_setting() {
    let (ui, mock) = open(1360.0, Mock::new());
    // PPT Limit on the PBO page: a number in range becomes a pending change.
    with_app(|a| a.nav_go("form:aod/0x104"));
    settle();
    with_app(|a| a.setting_commit("aod/0x9F", "200000"));
    settle();
    assert_eq!(read_app(|a| a.pending_list()), vec![("aod/0x9F".to_string(), PV::N(200000))]);
    assert!(shown(&ui, "1 changes"), "the count on Save");
    // Out of range: an error, no change.
    with_app(|a| a.setting_commit("aod/0x9F", "abc"));
    settle();
    assert!(shown(&ui, "a whole number"));
    // Save: the name is checked, the edits go to the backend, the saved file becomes the source.
    click(&ui, "Save");
    assert!(shown(&ui, "Save as an ASUS profile"));
    with_app(|a| a.dialog_edit("oc 230"));
    settle();
    with_app(|a| a.dialog_action("save"));
    settle();
    assert!(mock.calls.lock().unwrap().written.is_none(), "a name with a space is refused");
    with_app(|a| a.dialog_edit("oc230"));
    with_app(|a| a.dialog_action("save"));
    settle();
    let w = mock.calls.lock().unwrap().written.clone().expect("written");
    assert_eq!(w.0, "oc230");
    assert_eq!(w.1.len(), 1);
    assert_eq!(w.1[0].value, Some(200000));
    assert!(read_app(|a| a.pending_list()).is_empty());
    assert!(shown(&ui, "Saved F:\\oc230.CMO"));
}

#[test]
fn ai_tweaker_text_timing() {
    let (ui, _) = open(1360.0, Mock::new());
    with_app(|a| a.setting_commit("setup/0x300E", "32"));
    settle();
    assert_eq!(read_app(|a| a.pending_list()), vec![("setup/0x300E".to_string(), PV::T("32".into()))]);
    with_app(|a| a.setting_commit("setup/0x300E", "x"));
    with_app(|a| a.setting_path("setup/0x300E"));
    settle();
    assert!(shown(&ui, "Auto or an integer"));
}

#[test]
fn per_core_curve_optimizer() {
    let (ui, mock) = open(1360.0, Mock::new());
    let mock_field = |s: &str, f: &str| mock.cat.items.iter().find(|i| i.store.as_deref() == Some(s) && i.field.as_deref() == Some(f)).unwrap().id.clone();
    // Curve Optimizer = Per Core shows the per-core values (the BIOS hides them otherwise).
    let mode = mock_field("AodSetupRpl", "AodCurveOptimizer");
    with_app(move |a| a.set_pending(&mode, Some(PV::N(2))));
    // The page that holds AMD Overclocking's per-core values.
    with_app(|a| a.setting_path("aod/percore-sign-0"));
    settle();
    assert!(shown(&ui, "Core 15 Curve Optimizer"), "the per-core grid");
    with_app(|a| a.core_commit(3, "+12"));
    settle();
    let p = read_app(|a| a.pending_list());
    assert!(p.iter().any(|(id, v)| id.contains("-sign-") && *v == PV::N(0)), "{p:?}");
    assert!(p.iter().any(|(id, v)| id.contains("-magnitude-") && *v == PV::N(12)), "{p:?}");
    click(&ui, "Core 5 one lower");
    assert!(read_app(|a| a.pending_list()).len() > p.len());
}

#[test]
fn moving_a_card() {
    let (_ui, mock) = open(1360.0, Mock::new());
    let before = read_app(|a| a.layout_now());
    assert_eq!(before["bios"], (0, 0));
    // Grab the BIOS card's title, move it over PBO's cell: the two swap.
    with_app(|a| a.card_press("bios", 40.0, 10.0));
    with_app(|a| a.card_drag(300.0, 60.0));
    with_app(|a| a.card_drag(560.0, 60.0));
    settle();
    with_app(|a| a.card_release());
    settle();
    let after = read_app(|a| a.layout_now());
    assert_eq!(after["bios"], (0, 2));
    assert_eq!(after["pbo"], (0, 0));
    assert!(mock.calls.lock().unwrap().overview.is_some());
    // A small wobble is a click, not a move.
    with_app(|a| a.card_press("cpu", 300.0, 10.0));
    with_app(|a| a.card_drag(302.0, 12.0));
    with_app(|a| a.card_release());
    settle();
    assert_eq!(read_app(|a| a.layout_now())["cpu"], (0, 1));
}

#[test]
fn bios_update_flow() {
    let (ui, _) = open(1360.0, Mock::new());
    with_app(|a| a.nav_go("firmware"));
    settle();
    assert!(shown(&ui, "Download and check"));
    with_app(|a| a.fw_download("1817"));
    settle();
    assert!(shown(&ui, "BIOS 1817 passed every check"));
    let checks: Vec<String> = ui.get_fw().checks.iter().map(|c| c.t.to_string()).collect();
    assert_eq!(checks.last().map(String::as_str), Some("Settings catalogue: built in"), "the catalogue line of the checks");
    with_app(|a| a.fw_confirm());
    settle();
    assert!(shown(&ui, "Put BIOS 1817 on F:?"));
    with_app(|a| a.dialog_action("fwput"));
    settle();
    assert!(shown(&ui, "Remove ROG-STRIX-X870-I-GAMING-WIFI-ASUS-1817.CAP"), "the new file on the drive");
}

/// After an update the overview offers the snapshot of the old version; carrying it over makes it the starting point
/// and lists what did not go over; closing the notice is remembered.
#[test]
fn settings_carried_over_after_an_update() {
    use biostuner_desktop::api::Api;
    let (ui, mock) = open(1360.0, Mock::new());
    assert!(ui.get_notice().title.contains("your settings of BIOS 1681"), "{}", ui.get_notice().title);
    click(&ui, "Carry over");
    assert_eq!(read_app(|a| a.dialog_kind()).as_deref(), Some("Carried"));
    assert_eq!(ui.get_dialog().title, "Settings of BIOS 1681 carried over to 1805");
    assert_eq!((ui.get_dialog().list.row_count(), ui.get_dialog().lines.row_count()), (5, 1));
    click(&ui, "OK");
    assert!(ui.get_seed_label().contains("(BIOS 1681)"), "{}", ui.get_seed_label());
    click(&ui, "Close this notice");
    assert!(!ui.get_notice().title.contains("BIOS 1681"), "the notice is gone");
    assert_eq!(mock.info().notices_closed, vec![format!("carry:{}", biostuner_desktop::mock::OLD_SNAPSHOT)]);
}

/// The newest profile BiosTuner wrote is partly in the BIOS: the overview says so, its button lists the settings the
/// BIOS holds otherwise, and the profiles page marks it with a Details button.
#[test]
fn a_profile_partly_in_the_bios() {
    let (ui, _) = open(1360.0, Mock::new());
    click(&ui, "Close this notice");
    assert_eq!(ui.get_notice().title, "Profile oc200co: 10 of 12 changes in the BIOS");
    click(&ui, "Show them");
    assert_eq!(read_app(|a| a.dialog_kind()).as_deref(), Some("ProfileCheck"));
    let d = ui.get_dialog();
    assert_eq!(d.list.row_count(), 2);
    assert_eq!(d.list.row_data(0).unwrap().b, "Enabled → now Disabled");
    click(&ui, "OK");
    with_app(|a| a.nav_go("profiles"));
    settle();
    assert!(shown(&ui, "Details"), "the profile row offers the list");
}

/// With the hidden settings on, the ones the BIOS never shows are marked, and only those: a value that hides a setting
/// for now does not mark it, and neither does a visible twin.
#[test]
fn settings_the_bios_never_shows_are_marked() {
    let (ui, _) = open(1360.0, Mock::new());
    let rows = |ui: &AppWindow| ui.get_settings().iter().map(|s| (format!("{}{}{}", s.pre, s.hit, s.post).trim().to_string(), s.extra)).collect::<Vec<_>>();
    with_app(|a| a.nav_go("form:setup/0x2714"));
    settle();
    assert!(rows(&ui).iter().all(|r| !r.1), "nothing is marked among the settings the BIOS shows");
    assert!(!ui.get_form_sub().contains("never shows"));
    with_app(|a| a.set_show_hidden(true));
    settle();
    let r = rows(&ui);
    let bclk: Vec<_> = r.iter().filter(|r| r.0 == "BCLK Frequency").collect();
    assert!(bclk.len() == 2 && bclk.iter().all(|r| !r.1), "the number behind the text field: {bclk:?}");
    let dram = read_app(|a| a.form_ids()).into_iter().find(|f| read_app(|a| a.form_title_of(f)) == "DRAM Timing Control").unwrap();
    with_app(move |a| a.nav_go(&format!("form:{dram}")));
    settle();
    let r = rows(&ui);
    let n = r.iter().filter(|r| r.1).count();
    assert!(n > 0 && n < r.len(), "{n} of {}", r.len());
    assert!(ui.get_form_sub().contains("never shows"), "{}", ui.get_form_sub());
    let tip = |ui: &AppWindow, n: &str| ui.get_settings().iter().find(|s| s.extra && format!("{}{}{}", s.pre, s.hit, s.post).trim() == n).unwrap().extra_tip.to_string();
    assert!(tip(&ui, "DDR5 Nitro Mode").contains("in AMD Overclocking"), "{}", tip(&ui, "DDR5 Nitro Mode"));
    // A whole page: coloured in the tree.
    with_app(|a| a.nav_go("form:setup/0x2731"));
    settle();
    let nav: Vec<_> = ui.get_nav().iter().filter(|n| n.extra).map(|n| n.label.to_string()).collect();
    assert!(nav.contains(&"ACPI Settings".to_string()) && !nav.contains(&"Trusted Computing".to_string()), "{nav:?}");
    assert!(rows(&ui).iter().all(|r| r.1), "every setting of a page the BIOS never shows");
}

/// The save dialog says what to check: the same setting in another menu, and what a profile skips.
#[test]
fn save_dialog_warns() {
    let (ui, _) = open(1360.0, Mock::new());
    with_app(|a| a.setting_commit("aod/0x9F", "200000"));
    with_app(|a| a.open_save());
    settle();
    assert_eq!(ui.get_dialog().lines.row_count(), 0, "{:?}", read_app(|a| a.save_warnings()));
    with_app(|a| {
        a.dialog_close();
        a.set_pending("aod/0xAF", Some(PV::N(1)));
        a.set_pending("cbs/0x7034", Some(PV::N(0)));
        a.open_save();
    });
    settle();
    let l: Vec<String> = ui.get_dialog().lines.iter().map(|l| l.to_string()).collect();
    assert!(l.iter().any(|l| l.starts_with("Curve Optimizer: All Cores here, but Per Core in Ai Tweaker")), "{l:?}");
    assert!(l.iter().any(|l| l.starts_with("IOMMU: changing this in the BIOS also runs code")), "{l:?}");
}

/// A setting the BIOS file calls permanent is listed, locked.
#[test]
fn anti_rollback_is_locked() {
    let (ui, _) = open(1360.0, Mock::new());
    with_app(|a| a.set_show_hidden(true));
    with_app(|a| a.search("FAR Switch"));
    settle();
    let r: Vec<_> = ui.get_settings().iter().filter(|s| format!("{}{}{}", s.pre, s.hit, s.post).trim() == "FAR Switch").collect();
    assert_eq!(r.len(), 1);
    assert!(r[0].locked && r[0].disabled && r[0].lock_tip.contains("for good"));
}

/// The empty slots of DIMM Fit Pro are out of the page, and with the hidden settings they are marked and read only.
/// The firmware's nameless data is never listed.
#[test]
fn empty_slots_are_hidden_and_marked() {
    let (ui, _) = open(1360.0, Mock::new());
    with_app(|a| a.nav_go("form:setup/0x30CB"));
    settle();
    let names = |ui: &AppWindow| ui.get_settings().iter().map(|s| (format!("{}{}{}", s.pre, s.hit, s.post), s.unused, s.disabled)).collect::<Vec<_>>();
    let n = names(&ui);
    assert!(n.iter().any(|x| x.0 == "DIMM Fit Pro Loops"), "{n:?}");
    assert!(n.iter().all(|x| !x.1 && !x.0.contains("slot") && !x.0.contains("N/A")), "{n:?}");
    with_app(|a| a.set_show_hidden(true));
    settle();
    let n = names(&ui);
    let slots: Vec<_> = n.iter().filter(|x| x.0.contains(" slot ")).collect();
    assert_eq!(slots.len(), 20);
    assert!(slots.iter().all(|x| x.1 && x.2), "marked as not used, and not changeable");
    assert!(n.iter().all(|x| !x.0.trim().is_empty()), "no row without a name");
}

#[test]
fn no_drive_set() {
    let (ui, _) = open(1360.0, Mock::new().without_drive());
    click(&ui, "Save");
    assert!(shown(&ui, "Choose a drive first"));
}

#[test]
fn start_from_a_cmo_with_changes_asks_first() {
    let (ui, _) = open(1360.0, Mock::new());
    with_app(|a| a.setting_commit("aod/0x9F", "200000"));
    settle();
    click(&ui, "Load (now: BIOS 1805)");
    with_app(|a| a.dialog_action("seed-cmo"));
    settle();
    assert!(shown(&ui, "Discard 1 change?"));
    with_app(|a| a.dialog_action("discard"));
    settle();
    assert!(read_app(|a| a.pending_list()).is_empty());
    assert!(shown(&ui, "Load (now: oc200co.CMO)"));
}

#[test]
fn search_lists_name_matches_first() {
    let (ui, _) = open(1360.0, Mock::new());
    with_app(|a| a.search("curve optimizer"));
    settle();
    use slint::Model;
    let names: Vec<String> = ui.get_settings().iter().map(|s| format!("{}{}{}", s.pre, s.hit, s.post).to_lowercase()).collect();
    let first_help_only = names.iter().position(|n| !n.contains("curve optimizer")).unwrap_or(names.len());
    assert!(first_help_only > 0, "{names:?}");
    assert!(names[first_help_only..].iter().all(|n| !n.contains("curve optimizer")), "a name match after a help match: {names:?}");
}

#[test]
fn back_and_forward() {
    let (ui, _) = open(1360.0, Mock::new());
    assert!(!ui.get_can_back() && !ui.get_can_forward());
    with_app(|a| a.nav_go("form:aod/0x104"));
    with_app(|a| a.nav_go("firmware"));
    settle();
    assert!(ui.get_can_back() && !ui.get_can_forward());
    click(&ui, "Back");
    assert_eq!(read_app(|a| a.current_view()), View::Form("aod/0x104".into()));
    click(&ui, "Back");
    assert_eq!(read_app(|a| a.current_view()), View::Overview);
    assert!(!ui.get_can_back() && ui.get_can_forward());
    click(&ui, "Forward");
    assert_eq!(read_app(|a| a.current_view()), View::Form("aod/0x104".into()));
    // A new page after going back drops the pages ahead.
    with_app(|a| a.nav_go("settings"));
    settle();
    assert!(!ui.get_can_forward());
    with_app(|a| a.back());
    assert_eq!(read_app(|a| a.current_view()), View::Form("aod/0x104".into()));
    // The same page twice is one step.
    with_app(|a| a.nav_go("profiles"));
    with_app(|a| a.nav_go("profiles"));
    with_app(|a| a.back());
    assert_eq!(read_app(|a| a.current_view()), View::Form("aod/0x104".into()));
    // The buttons sit right before the search box, inside the title bar.
    let back = rect(&one(&ui, "Back"));
    let fwd = rect(&one(&ui, "Forward"));
    let search = rect(&one(&ui, "Search settings"));
    assert!(back.0 + back.2 <= fwd.0 && fwd.0 + fwd.2 <= search.0 - 6.0, "back {back:?} forward {fwd:?} search {search:?}");
    assert!(back.0 > 100.0 && back.1 >= 0.0 && back.1 + back.3 <= 32.0, "back {back:?}");
}

#[test]
fn tree_starts_closed() {
    let (ui, _) = open(1360.0, Mock::new());
    use slint::Model;
    let rows = |ui: &AppWindow| ui.get_nav().iter().collect::<Vec<_>>();
    let start = rows(&ui);
    assert!(start.iter().all(|r| r.depth == 0 && !r.open), "{:?}", start.iter().filter(|r| r.depth > 0 || r.open).map(|r| r.label.to_string()).collect::<Vec<_>>());
    // Opening a page opens the menus above it.
    with_app(|a| a.nav_go("form:aod/0x104"));
    settle();
    let now = rows(&ui);
    assert!(now.iter().any(|r| r.label == "AMD Overclocking" && r.open));
    assert!(now.iter().any(|r| r.depth > 0 && r.on));
}

/// Moves the pointer to a point of the window and lets the fades run.
fn hover_at(ui: &AppWindow, x: f32, y: f32) {
    ui.window().dispatch_event(slint::platform::WindowEvent::PointerMoved { position: slint::LogicalPosition::new(x, y) });
    for _ in 0..4 {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
        settle();
    }
}

fn center(e: &ElementHandle) -> (f32, f32) {
    let (p, s) = (e.absolute_position(), e.size());
    (p.x + s.width / 2.0, p.y + s.height / 2.0)
}

/// The buttons a card shows on hover stay shown while the pointer is on them or anywhere else on the card
/// (a hover area that does not contain them loses the hover to them, #28), and hide when the pointer leaves.
#[test]
fn card_buttons_stay_under_the_pointer() {
    let (ui, _) = open(1360.0, Mock::new());
    let close = one(&ui, "Remove BIOS from the overview");
    let grip = one(&ui, "Move BIOS");
    for (name, b) in [("close", &close), ("move", &grip)] {
        let s = b.size();
        assert!(s.width >= 23.5 && s.height >= 23.5, "{name} {}x{}", s.width, s.height);
    }
    let card: Vec<_> = ElementHandle::find_by_accessible_label(&ui, "BIOS").filter(|e| e.accessible_role() == Some(AccessibleRole::Groupbox)).collect();
    let (cx, cy) = center(&card[0]);
    hover_at(&ui, cx, cy);
    assert!(close.computed_opacity() > 0.9, "shown on the card: {}", close.computed_opacity());
    let (bx, by) = center(&close);
    hover_at(&ui, bx, by);
    assert!(close.computed_opacity() > 0.9, "shown under the pointer: {}", close.computed_opacity());
    let (gx, gy) = center(&grip);
    hover_at(&ui, gx, gy);
    assert!(grip.computed_opacity() > 0.9 && close.computed_opacity() > 0.9, "shown with the pointer on the grip");
    // a row and a link of the card keep them too
    let (lx, ly) = center(&one(&ui, "Update"));
    hover_at(&ui, lx, ly);
    assert!(close.computed_opacity() > 0.9, "shown with the pointer on a link of the card");
    hover_at(&ui, 5.0, 845.0);
    assert!(close.computed_opacity() < 0.1, "hidden off the card: {}", close.computed_opacity());
}

/// The copy button of a setting stays shown with the pointer on it, on the name or on the "more" link (#28).
#[test]
fn copy_button_stays_under_the_pointer() {
    let (ui, _) = open(1360.0, Mock::new());
    with_app(|a| a.nav_go("form:setup/0x2714"));
    settle();
    let copy = one(&ui, "Copy “Ai Overclock Tuner”");
    let s = copy.size();
    assert!(s.width >= 23.5 && s.height >= 23.5, "{}x{}", s.width, s.height);
    let (x, y) = center(&copy);
    hover_at(&ui, x, y);
    assert!(copy.computed_opacity() > 0.9, "shown under the pointer: {}", copy.computed_opacity());
    let (mx, my) = center(&one(&ui, "more"));
    hover_at(&ui, mx, my);
    assert!(copy.computed_opacity() > 0.9, "shown with the pointer on more: {}", copy.computed_opacity());
}
