//! The power button, and the screen being off.
//!
//! A short press locks, turns the screen off and asks Echo to put the machine to
//! sleep (`org.pyxis.power sleep`, which says no on a machine that can't: then it
//! stays at the dark screen). Held, it opens the shell's power menu
//! (`ShortcutTriggered power-menu`), at the moment it has been held long enough.
//! With the screen off, a press only turns it on again.
//!
//! systemd would turn the machine off at the first touch of the button.
//! `pyxis-power-key.service` tells it not to for as long as Evo runs.
//!
//! "Off" is a black picture with nothing to redraw, and the backlight's power off
//! where there is one. The output itself stays on: some panels come back dark after
//! that (the Galaxy Book2 tablet's), and on OLED black pixels are off anyway.

use std::{
    sync::{Mutex, MutexGuard},
    time::Duration,
};

use serde_json::{json, Value};
use smithay::backend::input::{InputBackend, InputEvent};

use crate::{state::Backend, EvoState};

/// Held this long, it is no longer a short press.
const HOLD: Duration = Duration::from_millis(600);
/// From the press to the dark: the lock's own animation (`spec::VEIL`) is over.
const DARK_AFTER: Duration = Duration::from_millis(700);
/// The machine slept if the two clocks moved apart by more than this.
const SLEPT: Duration = Duration::from_secs(1);
const WAKING: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Act {
    Lock,
    Menu,
    /// The screen goes dark; Echo is asked to sleep.
    Dark,
    Light,
}

#[derive(Debug, Default)]
struct Core {
    down: Option<Duration>,
    dark_at: Option<Duration>,
    dark: bool,
    asleep_for: Option<Duration>,
    woke_at: Option<Duration>,
}

impl Core {
    const fn new() -> Self {
        Self { down: None, dark_at: None, dark: false, asleep_for: None, woke_at: None }
    }

    fn press(&mut self, now: Duration) -> Option<Act> {
        if self.dark {
            self.dark = false;
            return Some(Act::Light);
        }
        // The press that woke the machine can arrive after it: it is not for sleeping again.
        if self.woke_at.is_none_or(|at| now > at + WAKING) {
            self.down = Some(now);
        }
        None
    }

    fn release(&mut self, now: Duration) -> Option<Act> {
        self.down.take()?;
        self.dark_at = Some(now + DARK_AFTER);
        Some(Act::Lock)
    }

    /// `slept` is how long the machine has been asleep since it started.
    fn tick(&mut self, now: Duration, locked: bool, slept: Duration) -> Option<Act> {
        let woke = self.asleep_for.is_some_and(|before| slept > before + SLEPT);
        self.asleep_for = Some(slept);
        if woke {
            self.woke_at = Some(now);
        }
        if self.down.is_some_and(|at| now >= at + HOLD) {
            self.down = None;
            return Some(Act::Menu);
        }
        if self.dark && (woke || !locked) {
            self.dark = false;
            return Some(Act::Light);
        }
        if self.dark_at.is_some_and(|at| now >= at) {
            self.dark_at = None;
            // Not locked after all: somebody was quicker with the password.
            if locked {
                self.dark = true;
                return Some(Act::Dark);
            }
        }
        None
    }

    fn input(&mut self) -> Option<Act> {
        std::mem::take(&mut self.dark).then_some(Act::Light)
    }
}

static CORE: Mutex<Core> = Mutex::new(Core::new());

fn core() -> MutexGuard<'static, Core> {
    CORE.lock().unwrap_or_else(|p| p.into_inner())
}

pub(crate) fn screen_is_off() -> bool {
    core().dark
}

pub(crate) fn state_json() -> Value {
    json!({ "off": screen_is_off() })
}

/// What the machine has slept since it started: one clock counts it, one doesn't.
fn slept() -> Duration {
    let read = |clock| {
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: `t` is a valid timespec for the call to fill in.
        unsafe { libc::clock_gettime(clock, &mut t) };
        Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
    };
    read(libc::CLOCK_BOOTTIME).saturating_sub(read(libc::CLOCK_MONOTONIC))
}

/// FB_BLANK_POWERDOWN and FB_BLANK_UNBLANK, for every backlight there is.
fn backlights(on: bool) {
    for entry in std::fs::read_dir("/sys/class/backlight").into_iter().flatten().flatten() {
        let file = entry.path().join("bl_power");
        if let Err(e) = std::fs::write(&file, if on { "0" } else { "4" }) {
            tracing::debug!("screen: {}: {e}", file.display());
        }
    }
}

/// Something was pressed or moved. The screen comes back for a keyboard or a mouse. Not
/// for a finger or the pen (`true`: nothing hears it): a tablet is carried by its screen.
pub(crate) fn swallows<B: InputBackend>(event: &InputEvent<B>) -> bool {
    if !screen_is_off() {
        return false;
    }
    match event {
        InputEvent::PointerMotion { .. }
        | InputEvent::PointerMotionAbsolute { .. }
        | InputEvent::PointerButton { .. }
        | InputEvent::PointerAxis { .. } => {
            if core().input().is_some() {
                backlights(true);
            }
            false
        }
        // The power button is a key too: `power_key` and `key_pressed` tell them apart.
        InputEvent::Keyboard { .. } | InputEvent::DeviceAdded { .. } | InputEvent::DeviceRemoved { .. } => false,
        _ => true,
    }
}

/// Any other key was pressed.
pub(crate) fn key_pressed() {
    if core().input().is_some() {
        backlights(true);
    }
}

impl<BackendData: Backend> EvoState<BackendData> {
    pub(crate) fn power_key(&mut self, pressed: bool) {
        let now = crate::anim::now();
        let act = if pressed { core().press(now) } else { core().release(now) };
        self.power_act(act);
    }

    pub(crate) fn power_key_tick(&mut self) {
        let act = core().tick(crate::anim::now(), super::lock::input_locked(), slept());
        self.power_act(act);
    }

    fn power_act(&mut self, act: Option<Act>) {
        let Some(act) = act else { return };
        tracing::info!("power button: {act:?}");
        match act {
            Act::Lock => {
                if !super::lock::input_locked() {
                    self.lock_screen(super::lock::Source::Key);
                }
            }
            Act::Menu => {
                #[cfg(feature = "echo-ipc")]
                let _ = self.echo_service.read().emit_shortcut_triggered("power-menu");
            }
            Act::Dark => {
                backlights(false);
                #[cfg(feature = "echo-ipc")]
                if let Err(e) = self.echo_service.read().media_key_remote("org.pyxis.power", "sleep", json!({})) {
                    tracing::debug!("power button: Echo was not asked to sleep: {e}");
                }
            }
            Act::Light => backlights(true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Duration = Duration::ZERO;
    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_short_press_locks_then_goes_dark_and_the_next_only_lights_up() {
        let mut c = Core::new();
        assert_eq!(c.press(ms(0)), None);
        assert_eq!(c.tick(ms(100), false, NONE), None);
        assert_eq!(c.release(ms(120)), Some(Act::Lock));
        assert_eq!(c.tick(ms(500), true, NONE), None, "the lock is still being drawn");
        assert_eq!(c.tick(ms(820), true, NONE), Some(Act::Dark));
        assert_eq!(c.tick(ms(900), true, NONE), None);
        assert_eq!(c.press(ms(5000)), Some(Act::Light));
        assert_eq!(c.release(ms(5100)), None, "that press was only for the light");
        assert_eq!(c.tick(ms(9000), true, NONE), None);
    }

    #[test]
    fn held_it_opens_the_menu_once_and_does_not_lock() {
        let mut c = Core::new();
        c.press(ms(0));
        assert_eq!(c.tick(ms(599), false, NONE), None);
        assert_eq!(c.tick(ms(600), false, NONE), Some(Act::Menu));
        assert_eq!(c.tick(ms(2000), false, NONE), None);
        assert_eq!(c.release(ms(2100)), None);
        assert_eq!(c.tick(ms(4000), false, NONE), None);
    }

    #[test]
    fn it_never_stays_dark_over_an_open_desktop() {
        let mut c = Core::new();
        c.press(ms(0));
        c.release(ms(50));
        assert_eq!(c.tick(ms(800), false, NONE), None, "unlocked before it went dark");
        c.press(ms(1000));
        c.release(ms(1050));
        assert_eq!(c.tick(ms(1800), true, NONE), Some(Act::Dark));
        assert_eq!(c.tick(ms(1900), false, NONE), Some(Act::Light));
    }

    #[test]
    fn other_input_and_waking_up_light_the_screen() {
        let dark = || Core { dark: true, asleep_for: Some(ms(0)), ..Core::new() };
        assert_eq!(dark().input(), Some(Act::Light));
        assert_eq!(Core::new().input(), None);
        assert_eq!(dark().tick(ms(10), true, ms(500)), None, "clocks drift a little");
        let mut c = dark();
        assert_eq!(c.tick(ms(10), true, ms(60_000)), Some(Act::Light));
        c.press(ms(200));
        assert_eq!(c.release(ms(300)), None, "the press that woke it");
        c.press(ms(2000));
        assert_eq!(c.release(ms(2100)), Some(Act::Lock));
    }
}
