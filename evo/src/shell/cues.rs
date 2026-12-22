//! Window sounds: the short cue a window makes as it closes, minimizes, comes
//! back, or changes between maximized and floating. Optional, off by default
//! (`pyxis.sound.windowSounds`, Settings → Sound).
//!
//! Evo fires them because Evo owns the motion, and a sound that is meant to
//! belong to a movement has to be timed by it:
//!
//! | Cue | Sounds as |
//! |---|---|
//! | `window-minimize` | the Droplet lands in its icon (the moment `MinimizeLanded` ripples it) |
//! | `window-restore` | the Rise leaves the icon |
//! | `window-maximize`, `window-unmaximize` | the frame starts to move, which is when the client has painted its new size, not when it was asked to |
//! | `window-close` | the Evaporate starts |
//! | show desktop | one `window-minimize` or `window-restore` for the lot, as the first window moves |
//!
//! Times come from the animation itself, so they follow its mode and scale:
//! in reduced motion the cue goes with the shorter fade, with animation off it
//! goes with the change.
//!
//! What stays silent: opening (the user has just clicked the thing), tiling,
//! fullscreen, a fit to the work area nobody asked for, the shell, a window
//! that was never shown or is not on screen, and everything while locked.
//!
//! A window has one cue waiting at most. A minimize turned round before it
//! landed is therefore only heard coming back.
//!
//! The volume, Do Not Disturb and the player are Echo's (`org.pyxis.sound`).
//! Playing is fire-and-forget: the compositor never waits for a sound.

use std::{
    cell::RefCell,
    sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    time::Duration,
};

use serde_json::{json, Value};

use super::WindowElement;
use crate::{anim, state::Backend, EvoState};

/// The setting, and where it lives.
pub const SETTING: &str = "pyxis.sound.windowSounds";
pub const SETTINGS_IFACE: &str = "org.pyxis.settings";
pub const SIGNAL_SETTING_CHANGED: &str = "SettingChanged";

/// How long a cue takes from here to the speaker: Echo starting the player,
/// and PipeWire's buffer. A cue whose moment is known ahead (a landing) is
/// sent this much early so that it is heard on it. Measured on the image; see
/// `sounds/README.md`.
pub const LEAD: Duration = Duration::from_millis(35);

/// Windows that go together (an app closing its three) make one sound: the
/// same cue again within this is dropped.
pub const TOGETHER: Duration = Duration::from_millis(120);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Close,
    Minimize,
    Restore,
    Maximize,
    Unmaximize,
}

impl Cue {
    const ALL: [Cue; 5] = [Cue::Close, Cue::Minimize, Cue::Restore, Cue::Maximize, Cue::Unmaximize];

    /// The sound's name in the theme.
    pub fn sound(self) -> &'static str {
        match self {
            Cue::Close => "window-close",
            Cue::Minimize => "window-minimize",
            Cue::Restore => "window-restore",
            Cue::Maximize => "window-maximize",
            Cue::Unmaximize => "window-unmaximize",
        }
    }
}

/// Written by the Echo thread, read by the compositor's.
static ENABLED: AtomicBool = AtomicBool::new(false);
static PLAYED: [AtomicU64; Cue::ALL.len()] = [const { AtomicU64::new(0) }; Cue::ALL.len()];

pub fn enabled() -> bool {
    ENABLED.load(Relaxed)
}

/// The setting's value, from `settings.get` when Evo connects. Anything but
/// `true` is off.
pub fn set_from_value(value: Option<&Value>) {
    let on = value.and_then(Value::as_bool).unwrap_or(false);
    if ENABLED.swap(on, Relaxed) != on {
        tracing::info!("window sounds: {}", if on { "on" } else { "off" });
    }
}

/// A `SettingChanged` body: ours, or some other key's.
pub fn on_setting_changed(body: &Value) {
    if is_ours(body) {
        set_from_value(body.get("value"));
    }
}

fn is_ours(body: &Value) -> bool {
    body.get("key").and_then(Value::as_str) == Some(SETTING)
}

/// `{enabled, played{sound: count}}`, for the suites (`GetWindowSoundState`).
pub fn state_json() -> Value {
    let played: serde_json::Map<String, Value> = Cue::ALL
        .into_iter()
        .map(|c| (c.sound().to_string(), json!(PLAYED[c as usize].load(Relaxed))))
        .collect();
    json!({ "enabled": enabled(), "played": played })
}

/// Cues waiting for their moment. Generic in what they belong to, and told
/// the time, so the rules can be tested without a window or a clock.
#[derive(Debug)]
struct Queue<T> {
    waiting: Vec<(T, Cue, Duration)>,
    last: Option<(Cue, Duration)>,
}

impl<T: PartialEq> Queue<T> {
    const fn new() -> Self {
        Self { waiting: Vec::new(), last: None }
    }

    /// `of` will sound `cue` at `due`, instead of whatever it had waiting.
    fn schedule(&mut self, of: T, cue: Cue, due: Duration) {
        self.waiting.retain(|(t, ..)| t != &of);
        self.waiting.push((of, cue, due));
    }

    /// The cue to play now, if any: of several due in one pass, the latest.
    fn take_due(&mut self, now: Duration) -> Option<Cue> {
        let mut due: Option<(Cue, Duration)> = None;
        self.waiting.retain(|(_, cue, at)| {
            let is_due = *at <= now;
            if is_due && due.is_none_or(|(_, best)| *at >= best) {
                due = Some((*cue, *at));
            }
            !is_due
        });
        let (cue, _) = due?;
        if self.last.is_some_and(|(last, at)| last == cue && now.saturating_sub(at) < TOGETHER) {
            return None;
        }
        self.last = Some((cue, now));
        Some(cue)
    }
}

thread_local! {
    static QUEUE: RefCell<Queue<WindowElement>> = const { RefCell::new(Queue::new()) };
}

/// `window` sounds `cue` at `at`, on the animation clock (`anim::now`): now for
/// something that is starting, later for a landing, which is sent `LEAD`
/// early.
pub fn at(window: &WindowElement, cue: Cue, at: Duration) {
    if enabled() {
        QUEUE.with(|q| q.borrow_mut().schedule(window.clone(), cue, at.saturating_sub(LEAD)));
    }
}

/// What is waiting on this thread, taken.
#[cfg(test)]
pub(crate) fn take_waiting_for_test() -> Vec<Cue> {
    QUEUE.with(|q| q.borrow_mut().waiting.drain(..).map(|(_, cue, _)| cue).collect())
}

impl<BackendData: Backend> EvoState<BackendData> {
    /// Play what is due (per event-loop pass).
    pub fn cues_tick(&mut self) {
        let cue = QUEUE.with(|q| {
            let mut q = q.borrow_mut();
            if !enabled() || super::lock::input_locked() {
                q.waiting.clear();
                return None;
            }
            q.take_due(anim::now())
        });
        let Some(cue) = cue else {
            return;
        };
        PLAYED[cue as usize].fetch_add(1, Relaxed);
        tracing::debug!("window sound: {}", cue.sound());
        #[cfg(feature = "echo-ipc")]
        if let Err(e) = self.echo_service.read().play_sound_remote(cue.sound()) {
            tracing::debug!("window sound: {e:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_cue_waits_for_its_moment_and_plays_once() {
        let mut q = Queue::new();
        q.schedule(1, Cue::Minimize, ms(300));
        assert_eq!(q.take_due(ms(299)), None);
        assert_eq!(q.take_due(ms(300)), Some(Cue::Minimize));
        assert_eq!(q.take_due(ms(900)), None);
    }

    #[test]
    fn a_minimize_turned_round_is_only_heard_coming_back() {
        let mut q = Queue::new();
        q.schedule(1, Cue::Minimize, ms(300));
        q.schedule(1, Cue::Restore, ms(120));
        assert_eq!(q.take_due(ms(120)), Some(Cue::Restore));
        assert_eq!(q.take_due(ms(400)), None, "the landing never happened");
    }

    #[test]
    fn another_windows_cue_is_left_alone() {
        let mut q = Queue::new();
        q.schedule(1, Cue::Minimize, ms(300));
        q.schedule(2, Cue::Restore, ms(100));
        assert_eq!(q.take_due(ms(100)), Some(Cue::Restore));
        assert_eq!(q.take_due(ms(300)), Some(Cue::Minimize));
    }

    #[test]
    fn windows_that_go_together_make_one_sound() {
        let mut q = Queue::new();
        for w in 0..3 {
            q.schedule(w, Cue::Close, ms(100 + 16 * w));
        }
        let heard = (100..400).filter_map(|t| q.take_due(ms(t))).count();
        assert_eq!(heard, 1);
        // Separate gestures are separate sounds.
        q.schedule(9, Cue::Close, ms(500));
        assert_eq!(q.take_due(ms(500)), Some(Cue::Close));
    }

    #[test]
    fn of_two_due_together_the_later_one_is_heard() {
        let mut q = Queue::new();
        q.schedule(1, Cue::Minimize, ms(90));
        q.schedule(2, Cue::Restore, ms(95));
        assert_eq!(q.take_due(ms(110)), Some(Cue::Restore));
        assert_eq!(q.take_due(ms(120)), None);
    }

    #[test]
    fn only_its_own_setting_counts() {
        assert!(is_ours(&json!({ "key": "pyxis.sound.windowSounds", "value": true })));
        assert!(!is_ours(&json!({ "key": "pyxis.sound.alertVolume", "value": true })));
        assert!(!is_ours(&json!({ "value": true })));
    }

    #[test]
    fn every_cue_is_in_the_theme() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../sounds/pyxis");
        for cue in Cue::ALL {
            assert!(dir.join(format!("{}.wav", cue.sound())).is_file(), "{}", cue.sound());
        }
    }
}
