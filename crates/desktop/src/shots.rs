//! Screenshots of the window with the stand-in backend (src/mock.rs), drawn by Slint's software renderer without a
//! display: `biostuner-shots OUT [scale] [width]`. For the README pictures and to look at a change.

use std::rc::Rc;
use std::sync::Arc;

use slint::ComponentHandle;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};

use biostuner_desktop::app::{App, install, with_app, PV};
use biostuner_desktop::mock::Mock;
use biostuner_desktop::{AppWindow, wire};

struct Headless(Rc<MinimalSoftwareWindow>);

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

struct Shooter {
    window: Rc<MinimalSoftwareWindow>,
    out: std::path::PathBuf,
    w: u32,
    h: u32,
}

impl Shooter {
    /// Draws until nothing changes any more (a resize can make the program fill new models) and saves a PNG.
    fn shot(&self, name: &str) {
        let mut buf = vec![slint::Rgb8Pixel::default(); (self.w * self.h) as usize];
        for _ in 0..8 {
            slint::platform::update_timers_and_animations();
            if !self.window.draw_if_needed(|r| {
                r.render(&mut buf, self.w as usize);
            }) {
                break;
            }
        }
        let bytes: Vec<u8> = buf.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
        let f = std::fs::File::create(self.out.join(format!("{name}.png"))).expect("png file");
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), self.w, self.h);
        enc.set_color(png::ColorType::Rgb);
        enc.write_header().and_then(|mut w| w.write_image_data(&bytes)).expect("png");
        println!("ok   {name}");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = std::path::PathBuf::from(args.get(1).cloned().unwrap_or_else(|| ".".into()));
    let scale: f32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let width: f32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(1360.0);
    std::fs::create_dir_all(&out).expect("folder");
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless(window.clone()))).expect("platform");
    let ui = AppWindow::new().expect("window");
    let mut app = App::new(Arc::new(Mock::new()), &ui);
    app.sync = true;
    // The mock's snapshot was taken 33 h before.
    app.now = || 1797689136 + 33 * 3600;
    install(app);
    wire::wire(&ui);
    let (w, h) = ((width * scale) as u32, (860.0 * scale) as u32);
    window.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: scale });
    window.set_size(slint::PhysicalSize::new(w, h));
    ui.show().expect("show");
    with_app(|a| a.start());
    let s = Shooter { window: window.clone(), out, w, h };
    s.shot("01-overview");
    // the pointer on the first card: its move and close buttons show
    window.dispatch_event(slint::platform::WindowEvent::PointerMoved { position: slint::LogicalPosition::new(width.min(1360.0) * 0.32, 300.0) });
    s.shot("01b-overview-card-hovered");
    window.dispatch_event(slint::platform::WindowEvent::PointerExited);
    with_app(|a| a.nav_go("form:setup/0x2714"));
    s.shot("02-ai-tweaker");
    with_app(|a| a.nav_go("form:aod/0x104"));
    s.shot("03-pbo");
    with_app(|a| a.nav_go("form:setup/0x2F7D"));
    s.shot("04-advanced-memory-voltages");
    with_app(|a| a.search("curve optimizer"));
    s.shot("05-search");
    with_app(|a| a.nav_go("firmware"));
    s.shot("06-bios-update");
    with_app(|a| a.fw_download("1817"));
    s.shot("07-bios-update-checked");
    with_app(|a| a.nav_go("profiles"));
    s.shot("08-profiles");
    with_app(|a| a.nav_go("snapshots"));
    with_app(|a| a.compare_snap("2026-12-19_14-05-36"));
    s.shot("09-snapshots");
    with_app(|a| a.nav_go("settings"));
    s.shot("10-settings");
    with_app(|a| {
        a.nav_go("form:aod/0x104");
        a.setting_commit("aod/0x9F", "200000");
    });
    with_app(|a| a.open_save());
    s.shot("11-save-dialog");
    with_app(|a| {
        a.dialog_close();
        a.nav_go("overview");
    });
    s.shot("12-overview-with-a-change");
    with_app(|a| {
        a.card_press("bios", 40.0, 10.0);
        a.card_drag(300.0, 230.0);
        a.card_drag(560.0, 240.0);
    });
    s.shot("13-moving-a-card");
    // DIMM Fit Pro: its settings alone, then with the hidden ones (the empty slots, marked as not used).
    with_app(|a| {
        a.card_release();
        a.discard_all();
        a.nav_go("form:setup/0x30CB");
    });
    s.shot("14-dimm-fit-pro");
    with_app(|a| a.set_show_hidden(true));
    s.shot("15-dimm-fit-pro-with-hidden-settings");
    // The settings the BIOS never shows, in violet.
    with_app(|a| a.search("nitro"));
    s.shot("16-settings-the-bios-never-shows");
    with_app(|a| {
        a.search("");
        a.nav_go("form:setup/0x2715");
    });
    s.shot("17-advanced-with-hidden-pages");
    // The save dialog with something to check.
    with_app(|a| {
        a.set_show_hidden(false);
        a.nav_go("form:aod/0x104");
        a.set_pending("aod/0xAF", Some(PV::N(1)));
        a.set_pending("cbs/0x7034", Some(PV::N(0)));
        a.open_save();
    });
    s.shot("18-save-dialog-with-warnings");
    with_app(|a| a.card_release());
    drop(ui);
}
