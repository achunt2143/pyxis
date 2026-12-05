//! The Slint window: draws a [`View`], turns clicks and keys into [`Event`]s.
//!
//! It owns no rules. `apply` copies a `View` onto the window's properties;
//! the callbacks send events (or, for a typed key, ask `text::parse` what it
//! means on the screen that is up). The window runs on the thread that calls
//! [`UiHandle::run`]; the hub's sink reaches it through
//! `slint::invoke_from_event_loop`.

use std::{cell::RefCell, sync::mpsc::Sender, time::Duration};

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{
    hub::{Input, Sink, Update},
    machine::{Event, Kind, View},
    text,
};

slint::include_modules!();

thread_local! {
    /// The screen on the window now, for decoding typed keys.
    static CURRENT: RefCell<Option<View>> = const { RefCell::new(None) };
}

/// Screen kind numbers, as `ui/recovery.slint` documents them.
fn kind_number(k: &Kind) -> i32 {
    match k {
        Kind::Menu { .. } => 0,
        Kind::Choice { .. } => 1,
        Kind::Confirm { .. } => 2,
        Kind::Typed { .. } => 3,
        Kind::Secret { .. } => 4,
        Kind::Busy { .. } => 5,
        Kind::Done { .. } => 6,
        Kind::Log => 7,
    }
}

/// Puts `v` on the window.
pub fn apply(w: &RecoveryWindow, v: &View) {
    CURRENT.with(|c| *c.borrow_mut() = Some(v.clone()));
    w.set_screen_title(v.title.clone().into());
    w.set_kind(kind_number(&v.kind));
    w.set_error(v.error.clone().unwrap_or_default().into());
    // Each new screen, and each retry, starts with an empty field.
    w.set_input_text(SharedString::new());
    w.set_log_text(SharedString::new());
    w.set_body(if matches!(v.kind, Kind::Log) { String::new() } else { v.lines.join("\n\n") }.into());
    w.set_fraction(-1.0);
    w.set_selected(0);
    w.set_danger(false);
    w.set_ok(true);

    let to_items = |items: &[crate::machine::MenuItem]| -> ModelRc<ItemData> {
        let rows: Vec<ItemData> = items
            .iter()
            .map(|i| ItemData {
                key: i.key.clone().into(),
                label: i.label.clone().into(),
                hint: i.hint.clone().into(),
                danger: i.danger,
            })
            .collect();
        ModelRc::new(VecModel::from(rows))
    };
    w.set_items(ModelRc::default());
    match &v.kind {
        Kind::Menu { items } | Kind::Choice { items } => w.set_items(to_items(items)),
        Kind::Confirm { yes, no, danger } => {
            w.set_yes_label(yes.clone().into());
            w.set_no_label(no.clone().into());
            w.set_danger(*danger);
            // A dangerous question starts on its way out.
            w.set_selected(if *danger { 1 } else { 0 });
        }
        Kind::Typed { .. } => w.set_field_label("Type it here".into()),
        Kind::Secret { label } => w.set_field_label(label.clone().into()),
        Kind::Busy { fraction } => w.set_fraction(fraction.unwrap_or(-1.0)),
        Kind::Done { ok } => w.set_ok(*ok),
        Kind::Log => w.set_log_text(v.lines.join("\n").into()),
    }
}

/// A window not yet running.
pub struct UiHandle {
    window: RecoveryWindow,
}

/// Creates the window (the backend is Slint's: `SLINT_BACKEND=linuxkms` on the
/// recovery image, the desktop's own elsewhere).
pub fn sink() -> UiHandle {
    UiHandle { window: RecoveryWindow::new().expect("create the recovery window") }
}

impl UiHandle {
    /// What tells the window about the machine. Callable from any thread.
    pub fn make_sink(&self) -> Sink {
        let weak = self.window.as_weak();
        Box::new(move |u: &Update| {
            let w = weak.clone();
            match u.clone() {
                Update::View(v) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(win) = w.upgrade() {
                            apply(&win, &v);
                        }
                    });
                }
                Update::Progress(p) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(win) = w.upgrade() {
                            apply(&win, &View::busy(&p));
                        }
                    });
                }
                Update::Rejected => {}
                Update::Exit(_) => {
                    let _ = slint::invoke_from_event_loop(|| {
                        // Let the last screen ("Restarting") be seen.
                        slint::Timer::single_shot(Duration::from_millis(700), || {
                            let _ = slint::quit_event_loop();
                        });
                    });
                }
            }
        })
    }

    pub fn window(&self) -> &RecoveryWindow {
        &self.window
    }

    /// Wires the window's input to `events` and runs until the machine exits.
    pub fn run(self, events: Sender<Input>) {
        self.wire(events);
        self.window.show().expect("show the recovery window");
        let _ = slint::run_event_loop_until_quit();
    }

    /// Connects every callback to `events`.
    pub fn wire(&self, events: Sender<Input>) {
        let w = &self.window;
        let send = |e: Event| {
            let tx = events.clone();
            move || {
                let _ = tx.send(Input::Event(e.clone()));
            }
        };
        w.on_yes(send(Event::Yes));
        w.on_no(send(Event::No));
        w.on_back(send(Event::Back));
        w.on_proceed(send(Event::Continue));
        let tx = events.clone();
        w.on_pick(move |i| {
            let _ = tx.send(Input::Event(Event::Pick(i.max(0) as usize)));
        });
        let tx = events.clone();
        w.on_submit(move |s| {
            let _ = tx.send(Input::Event(Event::Submit(s.to_string())));
        });
        let tx = events;
        w.on_quick_key(move |k| {
            // A typed key means whatever it would on the serial console.
            // Only lists and yes/no take single keys. A text field takes its
            // own (and, before it has appeared, a key must not be mistaken
            // for the first character of a password).
            let ev = CURRENT.with(|c| {
                c.borrow().as_ref().and_then(|v| match v.kind {
                    Kind::Menu { .. } | Kind::Choice { .. } | Kind::Confirm { .. } => text::parse(v, &k),
                    _ => None,
                })
            });
            if let Some(ev) = ev {
                let _ = tx.send(Input::Event(ev));
            }
        });
    }
}

