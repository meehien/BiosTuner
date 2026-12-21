#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! BiosTuner (Slint UI): the BIOS settings of the PC from Windows, saved as ASUS .CMO profiles for the BIOS to load,
//! and ASUS's BIOS files put on a drive for EZ Flash 3. Runs elevated (its manifest asks for it), as reading the
//! firmware variables needs an administrator. Frameless: the title bar is drawn by the app; Windows 11 adds the
//! shadow and the rounded corners.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use slint::ComponentHandle;
use slint::winit_030::{EventResult, WinitWindowAccessor, winit};

use biostuner_desktop::api::Api;
use biostuner_desktop::app::{App, install, with_app};
use biostuner_desktop::real::Real;
use biostuner_desktop::{AppWindow, wire};

fn main() {
    let real = Arc::new(Real::open());
    let place = real.window_place();
    let api: Arc<dyn Api> = real.clone();

    let selector = slint::BackendSelector::new().with_winit_window_attributes_hook(|a| {
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowAttributesExtWindows;
            a.with_undecorated_shadow(true)
        }
        #[cfg(not(windows))]
        a
    });
    selector.select().expect("a window backend");

    let ui = AppWindow::new().expect("window");
    install(App::new(api.clone(), &ui));
    wire::wire(&ui);

    // ---- the window: caption buttons, moving and resizing a frameless window, its place kept between runs
    let w = ui.as_weak();
    ui.on_win_min(move || {
        if let Some(u) = w.upgrade() {
            u.window().set_minimized(true);
        }
    });
    let w = ui.as_weak();
    ui.on_win_max(move || {
        if let Some(u) = w.upgrade() {
            let m = u.window().is_maximized();
            u.window().set_maximized(!m);
        }
    });
    let w = ui.as_weak();
    ui.on_win_drag(move || {
        if let Some(u) = w.upgrade() {
            u.window().with_winit_window(|ww| {
                let _ = ww.drag_window();
            });
        }
    });
    let w = ui.as_weak();
    ui.on_win_resize(move |d| {
        use winit::window::ResizeDirection as R;
        let dir = match d.as_str() {
            "w" => R::West,
            "e" => R::East,
            "n" => R::North,
            "s" => R::South,
            "nw" => R::NorthWest,
            "ne" => R::NorthEast,
            "sw" => R::SouthWest,
            _ => R::SouthEast,
        };
        if let Some(u) = w.upgrade() {
            u.window().with_winit_window(|ww| {
                let _ = ww.drag_resize_window(dir);
            });
        }
    });
    // The last place of the window while it was not maximised.
    let normal: Rc<Cell<Option<(i32, i32, u32, u32)>>> = Rc::new(Cell::new(place.map(|p| (p.0, p.1, p.2, p.3))));
    let n2 = normal.clone();
    ui.window().on_winit_window_event(move |sw, ev| {
        use winit::event::{ElementState, MouseButton, WindowEvent};
        // The back and forward buttons of the mouse move in the history of pages.
        if let WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } = ev {
            match button {
                MouseButton::Back => with_app(|a| a.back()),
                MouseButton::Forward => with_app(|a| a.forward()),
                _ => {}
            }
        }
        if matches!(ev, WindowEvent::Moved(_) | WindowEvent::Resized(_)) {
            if !sw.is_maximized() && !sw.is_minimized() {
                let (p, s) = (sw.position(), sw.size());
                n2.set(Some((p.x, p.y, s.width, s.height)));
            }
            // The caption shows maximise or restore.
            with_app(|_| {});
        }
        EventResult::Propagate
    });
    let close = {
        let w = ui.as_weak();
        let api = api.clone();
        let normal = normal.clone();
        move || {
            if let Some(u) = w.upgrade() {
                let max = u.window().is_maximized();
                if let Some((x, y, wd, h)) = normal.get() {
                    api.set_window((x, y, wd, h, max));
                }
            }
            api.save_settings();
            let _ = slint::quit_event_loop();
        }
    };
    let c2 = close.clone();
    ui.on_win_close(move || c2());
    ui.window().on_close_requested(move || {
        close();
        slint::CloseRequestResponse::HideWindow
    });

    match place {
        Some((x, y, wd, h, max)) => {
            ui.window().set_position(slint::PhysicalPosition::new(x, y));
            ui.window().set_size(slint::PhysicalSize::new(wd, h));
            if max {
                ui.window().set_maximized(true);
            }
        }
        None => ui.window().set_size(slint::LogicalSize::new(1360.0, 860.0)),
    }
    with_app(|a| a.start());
    ui.show().expect("show");
    ui.window().with_winit_window(|ww| {
        if place.is_none()
            && let Some(m) = ww.current_monitor()
        {
            let (ms, mp, s) = (m.size(), m.position(), ww.outer_size());
            ww.set_outer_position(winit::dpi::PhysicalPosition::new(mp.x + (ms.width as i32 - s.width as i32) / 2, mp.y + (ms.height as i32 - s.height as i32) / 2));
        }
        #[cfg(windows)]
        round_corners(ww);
    });
    ui.run().expect("run");
}

/// Windows 11 draws rounded corners only on framed windows unless asked.
#[cfg(windows)]
fn round_corners(w: &winit::window::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
    if let Ok(h) = w.window_handle()
        && let RawWindowHandle::Win32(h) = h.as_raw()
    {
        let pref = DWMWCP_ROUND;
        unsafe {
            let _ = DwmSetWindowAttribute(HWND(h.hwnd.get() as *mut _), DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as *const _, std::mem::size_of_val(&pref) as u32);
        }
    }
}
