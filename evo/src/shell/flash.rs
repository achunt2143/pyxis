//! The screen flashes for a critical notification, for someone who would not
//! hear it (`pyxis.sound.visualAlerts`, Settings → Sound; off by default).
//! Every other notification keeps its coloured edge, which Bloom draws.
//!
//! Evo draws it because it must be seen over anything: a fullscreen film, the
//! lock screen. It says only that something wants attention; the toast says
//! what.
//!
//! **Safe by construction.** Two soft pulses, under two a second, with at
//! least `GAP` before the next, however many alerts arrive: well below the
//! three flashes a second that can trigger a seizure (WCAG 2.3.1). Amber, not
//! the alert's red, because saturated red is the riskiest colour to flash.
//! With motion reduced or off it is one slow pulse. It is never dropped: the
//! user asked for it.

use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        Mutex,
    },
    time::Duration,
};

use serde_json::{json, Value};
use smithay::{
    backend::renderer::{
        element::{solid::SolidColorRenderElement, Id, Kind},
        utils::CommitCounter,
        Color32F,
    },
    utils::{Physical, Rectangle, Size},
};

use super::identity::SPINNER_YELLOW;
use crate::anim::{self, Mode};

pub const SETTING: &str = "pyxis.sound.visualAlerts";
pub const NOTIFICATION_IFACE: &str = "org.pyxis.notification";
pub const SIGNAL_SHOWN: &str = "NotificationShown";

const PULSE: Duration = Duration::from_millis(600);
/// One pulse, with motion reduced or off.
const SLOW: Duration = Duration::from_millis(1400);
const PEAK: f64 = 0.42;
/// From the start of one flash to the start of the next, at least.
const GAP: Duration = Duration::from_millis(4000);

static ENABLED: AtomicBool = AtomicBool::new(false);
static COUNT: AtomicU64 = AtomicU64::new(0);
/// When the last flash started, and whether it is the slow one.
static STARTED: Mutex<Option<(Duration, bool)>> = Mutex::new(None);

thread_local! {
    static TRACK: RefCell<Option<(Id, CommitCounter)>> = const { RefCell::new(None) };
}

fn started() -> std::sync::MutexGuard<'static, Option<(Duration, bool)>> {
    STARTED.lock().unwrap_or_else(|p| p.into_inner())
}

/// The setting's value; anything but `true` is off.
pub fn set_from_value(value: Option<&Value>) {
    ENABLED.store(value.and_then(Value::as_bool).unwrap_or(false), Relaxed);
}

pub fn on_setting_changed(body: &Value) {
    if body.get("key").and_then(Value::as_str) == Some(SETTING) {
        set_from_value(body.get("value"));
    }
}

/// `NotificationShown`, on the Echo thread.
pub fn on_notification(body: &Value) {
    if ENABLED.load(Relaxed) && is_critical(body) {
        let slow = anim::settings().mode != Mode::Full;
        if begin(&mut started(), anim::now(), slow) {
            COUNT.fetch_add(1, Relaxed);
        }
    }
}

fn is_critical(body: &Value) -> bool {
    let of = body.get("notification").unwrap_or(body);
    of.get("urgency").and_then(Value::as_str) == Some("critical")
}

/// Start a flash, unless one started too recently.
fn begin(last: &mut Option<(Duration, bool)>, now: Duration, slow: bool) -> bool {
    if last.is_some_and(|(at, _)| now.saturating_sub(at) < GAP) {
        return false;
    }
    *last = Some((now, slow));
    true
}

/// How strongly the colour covers the screen `t` in; `None` once it is over.
fn alpha(t: Duration, slow: bool) -> Option<f64> {
    let (pulse, count) = if slow { (SLOW, 1.0) } else { (PULSE, 2.0) };
    let x = t.as_secs_f64() / pulse.as_secs_f64();
    (x < count).then(|| PEAK * (std::f64::consts::PI * x.fract()).sin().powi(2))
}

/// `{enabled, flashes}`, for the suites (`GetFlashState`).
pub fn state_json() -> Value {
    json!({ "enabled": ENABLED.load(Relaxed), "flashes": COUNT.load(Relaxed) })
}

/// What to draw above everything, if a flash is on.
pub fn element(screen: Size<i32, Physical>) -> Option<SolidColorRenderElement> {
    let (at, slow) = (*started())?;
    let a = alpha(anim::now().saturating_sub(at), slow)? as f32;
    let [r, g, b] = SPINNER_YELLOW.map(|c| c as f32 / 255.0 * a);
    Some(TRACK.with(|track| {
        let mut track = track.borrow_mut();
        let (id, commit) = track.get_or_insert_with(|| (Id::new(), CommitCounter::default()));
        commit.increment();
        SolidColorRenderElement::new(
            id.clone(),
            Rectangle::from_size(screen),
            *commit,
            Color32F::new(r, g, b, a),
            Kind::Unspecified,
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_flash_starts_and_ends_clear_and_is_never_a_strobe() {
        for slow in [false, true] {
            let run: Vec<f64> = (0..5000).map_while(|t| alpha(ms(t), slow)).collect();
            assert!(run[0] < 0.01 && *run.last().unwrap() < 0.01);
            assert!(run.iter().all(|a| *a <= PEAK));
            let peaks = run.windows(3).filter(|w| w[1] > w[0] && w[1] >= w[2] && w[1] > PEAK * 0.9).count();
            assert_eq!(peaks, if slow { 1 } else { 2 });
            assert!(peaks as f64 / (run.len() as f64 / 1000.0) < 2.0, "under two a second");
            assert!(ms(run.len() as u64) < GAP);
        }
    }

    #[test]
    fn a_burst_of_alerts_is_one_flash() {
        let mut last = None;
        let n = (0..100).filter(|i| begin(&mut last, ms(i * 100), false)).count();
        assert_eq!(n, 3, "ten seconds of alerts, ten a second");
    }

    #[test]
    fn only_critical_ones() {
        assert!(is_critical(&json!({ "urgency": "critical" })));
        assert!(is_critical(&json!({ "notification": { "urgency": "critical" } })));
        assert!(!is_critical(&json!({ "notification": { "urgency": "normal" } })));
        assert!(!is_critical(&json!({})));
    }
}
