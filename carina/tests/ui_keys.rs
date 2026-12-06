//! The Slint window's wiring, driven headless: key presses and clicks reach
//! the machine's input as the events the screen means. One test, because a
//! Slint window lives on the thread that made it.

use std::{
    rc::Rc,
    sync::mpsc::{channel, Receiver},
    time::{Duration, Instant},
};

use carina::{
    fake::FakeBackend,
    hub::Input,
    machine::{Event, Machine, ERASE_PHRASE},
    ui::{apply, sink, RecoveryWindow},
};
use slint::{
    platform::{software_renderer::MinimalSoftwareWindow, software_renderer::RepaintBufferType, Platform, WindowAdapter, WindowEvent},
    ComponentHandle, PhysicalSize, PlatformError,
};

struct Headless(Rc<MinimalSoftwareWindow>, Instant);

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.0.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.1.elapsed()
    }
}

/// Lets the window build what the new screen shows (its text field, say).
fn settle(win: &MinimalSoftwareWindow) {
    slint::platform::update_timers_and_animations();
    win.draw_if_needed(|r| {
        let mut buf = vec![slint::Rgb8Pixel::default(); 1280 * 800];
        r.render(&mut buf, 1280);
    });
}

fn press(ui: &RecoveryWindow, text: &str) {
    let w = ui.window();
    w.dispatch_event(WindowEvent::KeyPressed { text: text.into() });
    w.dispatch_event(WindowEvent::KeyReleased { text: text.into() });
}

fn typed(ui: &RecoveryWindow, s: &str) {
    for c in s.chars() {
        press(ui, &c.to_string());
    }
}

fn take(rx: &Receiver<Input>) -> Vec<Event> {
    rx.try_iter()
        .map(|i| match i {
            Input::Event(e) => e,
            Input::Line(l) => panic!("the window sent a raw line: {l}"),
        })
        .collect()
}

const UP: &str = "\u{f700}";
const DOWN: &str = "\u{f701}";
const LEFT: &str = "\u{f702}";
const RETURN: &str = "\n";
const ESCAPE: &str = "\u{1b}";

#[test]
fn keys_and_clicks_become_the_events_the_screen_means() {
    let win = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    win.set_size(PhysicalSize::new(1280, 800));
    slint::platform::set_platform(Box::new(Headless(win.clone(), Instant::now()))).unwrap();
    let handle = sink();
    let (tx, rx) = channel();
    handle.wire(tx);
    let ui = handle.window();
    ui.show().unwrap();
    ui.window().dispatch_event(WindowEvent::WindowActiveChanged(true));

    let mut m = Machine::new(FakeBackend::demo());

    // Menu: a number picks that item; the arrows move the selection and Enter picks it.
    apply(ui, &m.view());
    press(ui, "3");
    assert_eq!(take(&rx), [Event::Pick(2)]);
    press(ui, DOWN);
    press(ui, DOWN);
    press(ui, UP);
    press(ui, RETURN);
    assert_eq!(take(&rx), [Event::Pick(1)]);
    // A letter that means nothing on a menu is ignored.
    press(ui, "z");
    assert!(take(&rx).is_empty());
    // Escape on any screen is Back (the machine ignores it on the menu).
    press(ui, ESCAPE);
    assert_eq!(take(&rx), [Event::Back]);

    // A dangerous confirm starts on Cancel: Enter must not run the reset.
    m.handle(Event::Pick(1), &mut |_| {});
    apply(ui, &m.view());
    press(ui, RETURN);
    assert_eq!(take(&rx), [Event::No]);
    press(ui, LEFT);
    press(ui, RETURN);
    assert_eq!(take(&rx), [Event::Yes]);
    press(ui, "n");
    assert_eq!(take(&rx), [Event::No]);
    press(ui, "y");
    assert_eq!(take(&rx), [Event::Yes]);

    // A password: typed text goes out whole on Enter, and is not a menu key.
    let mut m = Machine::new(FakeBackend::demo());
    m.handle(Event::Pick(6), &mut |_| {});
    apply(ui, &m.view());
    settle(&win);
    typed(ui, "pyx 1");
    assert!(take(&rx).is_empty(), "typing alone sends nothing");
    press(ui, RETURN);
    assert_eq!(take(&rx), [Event::Submit("pyx 1".into())]);
    // The field is empty again for the next screen or retry.
    apply(ui, &m.view());
    settle(&win);
    press(ui, ESCAPE);
    assert_eq!(take(&rx), [Event::Back]);

    // The erase phrase.
    let mut m = Machine::new(FakeBackend::demo());
    m.handle(Event::Pick(7), &mut |_| {});
    apply(ui, &m.view());
    settle(&win);
    typed(ui, ERASE_PHRASE);
    press(ui, RETURN);
    assert_eq!(take(&rx), [Event::Submit(ERASE_PHRASE.into())]);

    // A result: Enter goes back to the menu.
    let mut m = Machine::new(FakeBackend::demo());
    m.handle(Event::Pick(2), &mut |_| {});
    apply(ui, &m.view());
    settle(&win);
    press(ui, RETURN);
    assert_eq!(take(&rx), [Event::Continue]);

    // The log: Enter leaves it.
    let mut m = Machine::new(FakeBackend::demo());
    m.handle(Event::Pick(5), &mut |_| {});
    m.handle(Event::Pick(0), &mut |_| {});
    apply(ui, &m.view());
    settle(&win);
    press(ui, DOWN);
    assert!(take(&rx).is_empty(), "scrolling sends nothing");
    press(ui, RETURN);
    assert_eq!(take(&rx), [Event::Continue]);
}
