//! The rules of docs/ui-rules.md, checked on every page and dialog at three window widths: no text is cut (unless its
//! place is of fixed width and shows it on hover), no two texts overlap and no text leaves the window. Every text of
//! the UI is a Label, which says whether its text fits (theme.slint) while Dbg.on is set.

use std::sync::Arc;

use i_slint_backend_testing::ElementHandle;
use slint::ComponentHandle;

use biostuner_desktop::app::{App, install, read_app, with_app};
use biostuner_desktop::mock::Mock;
use biostuner_desktop::{AppWindow, Dbg, wire};

thread_local! {
    static UI: std::cell::RefCell<Option<slint::Weak<AppWindow>>> = const { std::cell::RefCell::new(None) };
}

/// A window of `w` x `h` with the mock. The height is large so that every page lies in the window without scrolling.
fn open(w: f32, h: f32) -> AppWindow {
    i_slint_backend_testing::init_no_event_loop();
    let ui = AppWindow::new().unwrap();
    ui.global::<Dbg>().set_on(true);
    let mut app = App::new(Arc::new(Mock::new()), &ui);
    app.sync = true;
    app.now = || 1797689136 + 33 * 3600;
    install(app);
    wire::wire(&ui);
    UI.with(|u| *u.borrow_mut() = Some(ui.as_weak()));
    ui.window().set_size(slint::LogicalSize::new(w, h));
    ui.show().unwrap();
    with_app(|a| a.start());
    settle(&ui);
    ui
}

fn settle(ui: &AppWindow) {
    for _ in 0..6 {
        let _ = ElementHandle::find_by_accessible_label(ui, "\u{0}").count();
        slint::platform::update_timers_and_animations();
        with_app(|_| {});
    }
}

#[derive(Debug, Clone)]
struct Txt {
    text: String,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    cut: bool,
}

fn texts(ui: &AppWindow) -> Vec<Txt> {
    ElementHandle::find_by_element_type_name(ui, "Label")
        .filter(|e| e.computed_opacity() > 0.01)
        .filter_map(|e| {
            let text = e.accessible_label()?.to_string();
            let (p, s) = (e.absolute_position(), e.size());
            (!text.trim().is_empty() && s.width > 0.5 && s.height > 0.5).then(|| Txt {
                text,
                x: p.x,
                y: p.y,
                w: s.width,
                h: s.height,
                cut: e.accessible_description().is_some_and(|d| d == "clipped"),
            })
        })
        .collect()
}

/// The rectangle of the open dialog, if one is open.
fn dialog(ui: &AppWindow) -> Option<(f32, f32, f32, f32)> {
    if !ui.get_has_dialog() {
        return None;
    }
    let title = ui.get_dialog().title.to_string();
    ElementHandle::find_by_accessible_label(ui, &title)
        .find(|e| e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Groupbox))
        .map(|e| (e.absolute_position().x, e.absolute_position().y, e.size().width, e.size().height))
}

/// What breaks a rule in the window as it is now.
fn faults(ui: &AppWindow, view: &str) -> Vec<String> {
    let all = texts(ui);
    let win = ui.window().size().to_logical(ui.window().scale_factor());
    let mut out = vec![];
    // Buttons: at least 24x24 px (WCAG 2.2 target size; docs/ui-rules.md), shown or revealed on hover.
    for b in ElementHandle::find_by_element_type_name(ui, "Rectangle")
        .chain(ElementHandle::find_by_element_type_name(ui, "TouchArea"))
        .filter(|e| e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Button))
    {
        let s = b.size();
        if s.width > 0.5 && (s.width < 23.5 || s.height < 23.5) {
            out.push(format!("{view}: small button {:?}: {:.0}x{:.0}", b.accessible_label().unwrap_or_default(), s.width, s.height));
        }
    }
    for t in &all {
        if t.cut {
            out.push(format!("{view}: cut: {:?} at {:.0},{:.0} {:.0}x{:.0}", t.text, t.x, t.y, t.w, t.h));
        }
        if t.x < -0.5 || t.x + t.w > win.width + 0.5 {
            out.push(format!("{view}: outside the window: {:?} at x {:.0} w {:.0}", t.text, t.x, t.w));
        }
    }
    // Overlaps: in a dialog only among the texts of the dialog (the page lies under it).
    let set: Vec<&Txt> = match dialog(ui) {
        Some((dx, dy, dw, dh)) => all.iter().filter(|t| t.x >= dx - 0.5 && t.y >= dy - 0.5 && t.x + t.w <= dx + dw + 0.5 && t.y + t.h <= dy + dh + 0.5).collect(),
        None => all.iter().collect(),
    };
    for (i, a) in set.iter().enumerate() {
        for b in &set[i + 1..] {
            let ox = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
            let oy = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
            if ox > 1.0 && oy > 1.0 {
                out.push(format!("{view}: overlap: {:?} at {:.0},{:.0} and {:?} at {:.0},{:.0}", a.text, a.x, a.y, b.text, b.x, b.y));
            }
        }
    }
    out
}

fn check(ui: &AppWindow, view: &str, found: &mut Vec<String>) {
    settle(ui);
    found.extend(faults(ui, view));
}

/// Every view of the app at one width.
fn walk(w: f32) -> Vec<String> {
    let ui = open(w, 40000.0);
    let mut found = vec![];
    check(&ui, "overview", &mut found);
    // every page of the catalogue, with and without the hidden settings
    let forms: Vec<String> = read_app(|a| a.form_ids());
    for f in &forms {
        let k = format!("form:{f}");
        with_app(move |a| a.nav_go(&k));
        check(&ui, &format!("page {f}"), &mut found);
    }
    with_app(|a| a.set_show_hidden(true));
    // The page with the empty slots too.
    for f in forms.iter().take(40).chain(forms.iter().filter(|f| *f == "setup/0x30CB")) {
        let k = format!("form:{f}");
        with_app(move |a| a.nav_go(&k));
        check(&ui, &format!("page {f} with hidden"), &mut found);
    }
    with_app(|a| a.set_show_hidden(false));
    for q in ["curve optimizer", "voltage", "pmic"] {
        with_app(move |a| a.search(q));
        check(&ui, &format!("search {q}"), &mut found);
    }
    with_app(|a| a.nav_go("firmware"));
    check(&ui, "bios update", &mut found);
    with_app(|a| a.fw_download("1817"));
    check(&ui, "bios update checked", &mut found);
    with_app(|a| a.fw_desc("1817"));
    check(&ui, "bios update notes open", &mut found);
    with_app(|a| a.fw_confirm());
    check(&ui, "dialog put on drive", &mut found);
    with_app(|a| a.dialog_close());
    with_app(|a| a.nav_go("profiles"));
    check(&ui, "profiles", &mut found);
    with_app(|a| a.nav_go("snapshots"));
    with_app(|a| a.compare_snap("2026-12-19_14-05-36"));
    check(&ui, "snapshots", &mut found);
    with_app(|a| a.nav_go("settings"));
    check(&ui, "settings", &mut found);
    // changes, then every dialog
    with_app(|a| {
        a.setting_commit("aod/0x9F", "200000");
        a.setting_commit("setup/0x300E", "32");
        a.nav_go("overview");
    });
    check(&ui, "overview with changes", &mut found);
    // A card of a page with a long title, in a narrow column.
    let long = read_app(|a| a.form_ids()).into_iter().max_by_key(|f| read_app(|a| a.form_title_of(f)).len()).unwrap();
    with_app(move |a| {
        a.nav_go(&format!("form:{long}"));
        a.toggle_pin();
        a.nav_go("overview");
    });
    check(&ui, "overview with a pinned page", &mut found);
    // Changes with something to check before saving.
    with_app(|a| {
        a.set_pending("aod/0xAF", Some(biostuner_desktop::app::PV::N(1)));
        a.set_pending("cbs/0x7034", Some(biostuner_desktop::app::PV::N(0)));
    });
    for (name, open) in [
        ("save", (|a: &mut App| a.open_save()) as fn(&mut App)),
        ("load", |a: &mut App| a.load_dialog()),
        ("add a card", |a: &mut App| a.add_card()),
        ("restart", |a: &mut App| a.restart_dialog(true)),
        ("delete snapshot", |a: &mut App| a.delete_snap("2026-12-19_14-05-36")),
        ("discard", |a: &mut App| a.start_from(biostuner_desktop::app::SeedCmd::Bios)),
        ("catalogue imported", |a: &mut App| a.import_catalogue()),
        ("error", |a: &mut App| a.show_error("The profile was not written", "write F:\\oc230.CMO: the drive is write protected (os error 19)")),
    ] {
        with_app(move |a| open(a));
        check(&ui, &format!("dialog {name}"), &mut found);
        with_app(|a| a.dialog_close());
    }
    // A snapshot of the BIOS before the update, carried over.
    with_app(|a| {
        a.discard_all();
        a.start_from(biostuner_desktop::app::SeedCmd::Snapshot(biostuner_desktop::mock::OLD_SNAPSHOT.into()));
    });
    check(&ui, "dialog carried over", &mut found);
    with_app(|a| a.dialog_close());
    with_app(|a| a.profile_check("F:\\oc200co.CMO"));
    check(&ui, "dialog profile check", &mut found);
    with_app(|a| a.dialog_close());
    found
}

fn report(w: f32) {
    let found = walk(w);
    if let Ok(dir) = std::env::var("LAYOUT_FAULTS") {
        let _ = std::fs::write(format!("{dir}/faults-{w}.txt"), found.join("\n"));
    }
    assert!(found.is_empty(), "{} faults at {w} px:\n{}", found.len(), found.iter().take(60).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn rules_hold_at_1080() {
    report(1080.0);
}

#[test]
fn rules_hold_at_1360() {
    report(1360.0);
}

#[test]
fn rules_hold_at_1920() {
    report(1920.0);
}
