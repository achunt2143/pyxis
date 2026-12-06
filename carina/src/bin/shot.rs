//! Renders every screen of the recovery UI to a PNG, headless, with Slint's
//! software renderer: no display, no KMS. For looking at the design and for
//! the hand-over screenshots.
//!
//! ```text
//! cargo run -p carina --features ui --bin pyxis-carina-shot -- target/carina-shots [WIDTHxHEIGHT]
//! ```
//!
//! Screens come from the real state machine over the fake backend, so what is
//! drawn is what a person would reach.

use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use carina::{
    backend::Progress,
    fake::FakeBackend,
    machine::{Event, Machine, View, ERASE_PHRASE},
    ui::{apply, RecoveryWindow},
};
use slint::{
    platform::{
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType, SoftwareRenderer},
        Platform, WindowAdapter,
    },
    ComponentHandle, PhysicalSize, PlatformError, Rgb8Pixel,
};

struct Headless {
    window: Rc<MinimalSoftwareWindow>,
    start: Instant,
}

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.start.elapsed()
    }
}

fn render(window: &MinimalSoftwareWindow, w: u32, h: u32) -> Vec<u8> {
    let mut buf = vec![Rgb8Pixel::default(); (w * h) as usize];
    // Animations (busy) need a frame or two to settle.
    for _ in 0..3 {
        slint::platform::update_timers_and_animations();
        window.draw_if_needed(|r: &SoftwareRenderer| {
            r.render(&mut buf, w as usize);
        });
    }
    buf.iter().flat_map(|p| [p.r, p.g, p.b]).collect()
}

fn save(path: &std::path::Path, rgb: &[u8], w: u32, h: u32) {
    let file = std::fs::File::create(path).expect("create png");
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().and_then(|mut wr| wr.write_image_data(rgb)).expect("write png");
}

fn step(m: &mut Machine<FakeBackend>, e: Event) {
    m.handle(e, &mut |_| {});
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = PathBuf::from(args.next().unwrap_or_else(|| "target/carina-shots".into()));
    let (w, h) = args
        .next()
        .and_then(|s| s.split_once('x').map(|(a, b)| (a.parse().ok(), b.parse().ok())))
        .and_then(|(a, b)| Some((a?, b?)))
        .unwrap_or((1280u32, 800u32));
    std::fs::create_dir_all(&out).expect("make the output directory");

    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    window.set_size(PhysicalSize::new(w, h));
    slint::platform::set_platform(Box::new(Headless { window: window.clone(), start: Instant::now() })).unwrap();
    let ui = RecoveryWindow::new().unwrap();
    ui.show().unwrap();

    let shots: Rc<RefCell<Vec<(String, View)>>> = Rc::default();
    let add = |name: &str, v: View| shots.borrow_mut().push((name.to_string(), v));

    let fresh = || Machine::new(FakeBackend::demo());

    add("01-menu", fresh().view());

    let mut m = fresh();
    step(&mut m, Event::Pick(0));
    add("02-other-version", m.view());

    let mut m = fresh();
    step(&mut m, Event::Pick(1));
    add("03-reset-confirm", m.view());

    let mut m = fresh();
    step(&mut m, Event::Pick(7));
    step(&mut m, Event::Submit("erase".into()));
    add("04-erase-typed-wrong", m.view());

    let mut m = fresh();
    step(&mut m, Event::Pick(6));
    step(&mut m, Event::Submit("nope".into()));
    add("05-password-wrong", m.view());

    let mut m = fresh();
    m.backend_mut().lock_data("pw");
    step(&mut m, Event::Pick(3));
    add("06-passphrase", m.view());

    add("07-busy-copy", View::busy(&Progress::new("Copying home", Some(0.42))));
    add("08-busy-unknown", View::busy(&Progress::new("Checking your files' disk", None)));

    let mut m = fresh();
    step(&mut m, Event::Pick(3));
    add("09-usb-pick", m.view());

    let mut m = fresh();
    step(&mut m, Event::Pick(4));
    step(&mut m, Event::Pick(0));
    add("10-reinstall-confirm", m.view());

    let mut m = fresh();
    step(&mut m, Event::Pick(7));
    step(&mut m, Event::Submit(ERASE_PHRASE.into()));
    add("11-done-ok", m.view());

    let mut m = fresh();
    m.backend_mut().usb.clear();
    step(&mut m, Event::Pick(3));
    add("12-done-failed", m.view());

    let mut m = fresh();
    step(&mut m, Event::Pick(5));
    step(&mut m, Event::Pick(0));
    add("13-log", m.view());

    let mut m = fresh();
    step(&mut m, Event::Pick(7));
    add("14-erase-confirm", m.view());

    for (name, view) in shots.borrow().iter() {
        apply(&ui, view);
        let rgb = render(&window, w, h);
        let path = out.join(format!("{name}.png"));
        save(&path, &rgb, w, h);
        println!("{}", path.display());
    }
}
