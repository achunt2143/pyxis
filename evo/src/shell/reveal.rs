//! When the splash's picture is held, when it opens, and when it comes back.
//! What it looks like is `anim::reveal`.
//!
//! - **Hold.** On the first start of a boot Evo draws the splash's last frame
//!   at once, and the shell loads underneath. A restarted Evo does not hold:
//!   `REVEALED` says this boot has had its reveal.
//! - **Ready.** Bloom says `ShellReady {surface}` once for its desktop (the
//!   wallpaper has drawn) and once for its overlay (the strip and the launch
//!   bar are laid out). Both, and the reveal starts. A first buffer is not
//!   enough: vela's is blank. If one side never reports, `PATIENCE` after the
//!   shell's first buffer is enough, and `LIMIT` after that is enough for
//!   anything: a broken shell must not hold the screen.
//! - **Sound.** Evo asks Echo for the start-up sound itself, `sound_lead`
//!   ahead of the film's first frame, so each click lands on its shape and the
//!   chord on the light. Echo decides whether it is heard (Settings →
//!   Sound).
//! - **Closing.** Echo says `org.pyxis.power` `Closing` before it closes the
//!   apps. The desktop's ring closes and the shapes stay up until Evo is
//!   stopped; the shutdown splash carries on from there. If the machine is
//!   still here `CLOSING_LIMIT` later, the desktop comes back.
//!
//! The reveal holds back nothing else. Input goes where it always would, and
//! the health check still watches the shell's first buffer
//! (`first_paint`), which this does not delay.
//!
//! `Core` is pure, with injected time. The Echo thread feeds it and the
//! compositor thread draws from it.

use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Mutex, MutexGuard,
    },
    time::Duration,
};

use serde_json::{json, Value};
use smithay::{
    utils::{IsAlive, Physical, Size},
};
use tracing::info;

use crate::{
    anim::{
        self,
        bloom::{self, BloomFx},
        clear,
        curve::{Animation, Timing, Vec2, EXPO_OUT},
        reveal::{self, Look},
        window::{Origin, TransformAnim},
        AnimKind, AnimationSettings, WindowAnim,
    },
    state::Backend,
    EvoState,
};

use super::sound_lead;

pub const POWER_IFACE: &str = "org.pyxis.power";
pub const SIGNAL_CLOSING: &str = "Closing";

/// Written as the reveal starts, so a restarted Evo goes straight to the
/// desktop. JSON: the milliseconds since the kernel started at Evo's first
/// frame, when the shell was ready, and when the desktop was whole.
const REVEALED: &str = "/run/pyxis/revealed";
const PLYMOUTH_PID: &str = "/run/plymouth/pid";

/// How long after the shell's first buffer a missing report is waited for.
/// Longer than Bloom's own 8 s before the desktop draws the bars itself.
const PATIENCE: Duration = Duration::from_secs(12);
/// How long the picture is held for a shell that shows nothing at all. Well
/// inside the health check's 120 s, which this does not affect.
const LIMIT: Duration = Duration::from_secs(40);
/// How long after `Closing` the machine is given to go down.
const CLOSING_LIMIT: Duration = Duration::from_secs(45);

/// The shell's bars come up as the ring passes them.
const BARS_AFTER: Duration = Duration::from_millis(330);
const BARS: Duration = Duration::from_millis(480);
const BARS_RISE_PX: f64 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// The desktop, with nothing over it.
    Done,
    /// The shapes, waiting.
    Hold { since: Duration },
    /// Opening from `start`, from the loop's `phase`. `back`: from a shutdown
    /// that did not happen, so without the film.
    Opening { start: Duration, phase: f64, how: How, back: bool },
    /// Closing from `start`, then waiting on the shapes.
    Closing { start: Duration, how: How },
}

/// Full motion at a time scale, or a crossfade of this length.
#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    Motion(f64),
    Fade(Duration),
}

impl How {
    /// `None`: a cut.
    fn from(settings: &AnimationSettings) -> Option<Self> {
        if settings.motion() {
            let slowed = settings.duration(reveal::OPEN)?;
            return Some(How::Motion(slowed.as_secs_f64() / reveal::OPEN.as_secs_f64()));
        }
        settings.duration(reveal::FADE).map(How::Fade)
    }

    /// `secs` as written.
    fn length(self, secs: f64) -> Duration {
        match self {
            How::Motion(k) => Duration::from_secs_f64(secs * k),
            How::Fade(d) => d,
        }
    }
}

fn opening_secs(back: bool) -> f64 {
    if back {
        reveal::returning_secs()
    } else {
        reveal::opening_secs()
    }
}

#[derive(Debug)]
struct Core {
    stage: Stage,
    desktop: bool,
    overlay: bool,
    painted: Option<Duration>,
    why: &'static str,
    /// When to ask for the start-up sound.
    sound: Option<Duration>,
    /// How far ahead of the film that is (`sound_lead`).
    lead: Duration,
}

impl Core {
    const fn new() -> Self {
        Self { stage: Stage::Done, desktop: false, overlay: false, painted: None, why: "", sound: None, lead: sound_lead::DEFAULT }
    }

    fn hold(&mut self, now: Duration) {
        *self = Self { stage: Stage::Hold { since: now }, ..Self::new() };
    }

    /// Why the reveal should start now, if it should.
    fn ready(&self, now: Duration) -> Option<&'static str> {
        let Stage::Hold { since } = self.stage else { return None };
        if self.desktop && self.overlay {
            return Some("ready");
        }
        if self.painted.is_some_and(|at| now.saturating_sub(at) >= PATIENCE) {
            return Some("only part of the shell reported");
        }
        (now.saturating_sub(since) >= LIMIT).then_some("no shell")
    }

    /// Start opening, or cut to the desktop when `how` is `None`.
    fn open(&mut self, now: Duration, how: Option<How>, why: &'static str) {
        let (phase, back) = match self.stage {
            Stage::Hold { since } => (reveal::phase(now.saturating_sub(since)), false),
            // Back from a shutdown that did not happen.
            Stage::Closing { start, how } => {
                (reveal::phase(now.saturating_sub(start + how.length(reveal::closing_secs()))), true)
            }
            _ => return,
        };
        self.why = why;
        self.sound = (!back).then_some(match how {
            Some(How::Motion(k)) => (now + reveal::LEAD_IN.mul_f64(k)).saturating_sub(self.lead),
            _ => now,
        });
        self.stage = match how {
            Some(how) => Stage::Opening { start: now, phase, how, back },
            None => Stage::Done,
        };
    }

    /// Once, when the start-up sound is due.
    fn sound_due(&mut self, now: Duration) -> bool {
        self.sound.take_if(|at| *at <= now).is_some()
    }

    fn close(&mut self, now: Duration, how: Option<How>) {
        if matches!(self.stage, Stage::Closing { .. } | Stage::Hold { .. }) {
            return;
        }
        self.stage = Stage::Closing { start: now, how: how.unwrap_or(How::Fade(Duration::ZERO)) };
    }

    /// What to draw over the desktop `None` for nothing.
    fn look(&self, now: Duration, screen: Size<i32, Physical>) -> Option<Look> {
        match self.stage {
            Stage::Done => None,
            Stage::Hold { since } => Some(Look { logo: 1.0, ..Look::hold(reveal::phase(now.saturating_sub(since))) }),
            Stage::Opening { start, phase, how, back } => {
                let t = now.saturating_sub(start);
                if t >= how.length(opening_secs(back)) {
                    return None;
                }
                Some(match how {
                    How::Motion(k) if back => Look::returning(phase, t.as_secs_f64() / k),
                    How::Motion(k) => Look::opening(phase, t.as_secs_f64() / k),
                    How::Fade(d) => Look {
                        alpha: 1.0 - t.as_secs_f64() / d.as_secs_f64(),
                        logo: if back { 0.0 } else { 1.0 },
                        ..Look::hold(phase)
                    },
                })
            }
            Stage::Closing { start, how } => {
                let t = now.saturating_sub(start);
                let rest = reveal::phase(Duration::ZERO);
                let length = how.length(reveal::closing_secs());
                if t >= length {
                    return Some(Look::hold(reveal::phase(t - length)));
                }
                Some(match how {
                    How::Motion(k) => Look::closing(t.as_secs_f64() / k, screen),
                    How::Fade(d) => Look { alpha: t.as_secs_f64() / d.as_secs_f64(), ..Look::hold(rest) },
                })
            }
        }
    }

    fn finish(&mut self, now: Duration) -> bool {
        let over = matches!(self.stage, Stage::Opening { start, how, back, .. }
            if now.saturating_sub(start) >= how.length(opening_secs(back)));
        if over {
            self.stage = Stage::Done;
        }
        over
    }

    fn overstayed(&self, now: Duration) -> bool {
        matches!(self.stage, Stage::Closing { start, .. } if now.saturating_sub(start) >= CLOSING_LIMIT)
    }

    fn name(&self) -> &'static str {
        match self.stage {
            Stage::Done => "done",
            Stage::Hold { .. } => "hold",
            Stage::Opening { .. } => "opening",
            Stage::Closing { .. } => "closing",
        }
    }
}

static CORE: Mutex<Core> = Mutex::new(Core::new());
/// Whether there is anything to do: the per-frame and per-commit checks stop
/// here once the desktop is up.
static LIVE: AtomicBool = AtomicBool::new(false);
static DRAWN: AtomicBool = AtomicBool::new(false);
static FIRST_FRAME: AtomicBool = AtomicBool::new(false);
static TIMES: Mutex<[Option<u64>; 3]> = Mutex::new([None; 3]);
/// `Closing`, from the Echo thread: 1 going down, 2 not after all.
static ASKED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn core() -> MutexGuard<'static, Core> {
    CORE.lock().unwrap_or_else(|p| p.into_inner())
}

fn revealed_path() -> PathBuf {
    std::env::var_os("PYXIS_REVEALED_FILE").map(PathBuf::from).unwrap_or_else(|| REVEALED.into())
}

/// Whether Plymouth has the screen now, its last frame still on it.
pub fn splash_is_up() -> bool {
    std::path::Path::new(PLYMOUTH_PID).exists()
}

/// Called once, before the first frame, by the backend that owns the screen.
/// `EVO_REVEAL=off` goes straight to the desktop.
pub fn begin() {
    let off = std::env::var("EVO_REVEAL").is_ok_and(|v| v == "off");
    if off || revealed_path().exists() {
        return;
    }
    // Without the splash the logo has gone already.
    if splash_is_up() {
        reveal::keep_logo();
    }
    let lead = sound_lead::get();
    let mut held = core();
    held.hold(anim::now());
    held.lead = lead;
    drop(held);
    LIVE.store(true, Relaxed);
    info!("reveal: holding the splash's picture");
}

/// Milliseconds since the kernel started.
fn uptime_ms() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/uptime").ok()?;
    let secs: f64 = text.split_whitespace().next()?.parse().ok()?;
    Some((secs * 1000.0) as u64)
}

fn mark(which: usize) {
    if let Ok(mut times) = TIMES.lock() {
        times[which] = uptime_ms();
    }
}

fn write_revealed() {
    let path = revealed_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&path, format!("{}\n", times_json())) {
        tracing::warn!("reveal: cannot write {}: {e}", path.display());
    }
}

fn times_json() -> Value {
    let t = TIMES.lock().map(|t| *t).unwrap_or_default();
    json!({ "first_frame_ms": t[0], "ready_ms": t[1], "desktop_ms": t[2] })
}

/// A frame of ours is on the screen: Plymouth, which kept its own up until
/// now, can go. `--retain-splash`, or it would clear the display on its way.
pub fn note_frame_shown() {
    if FIRST_FRAME.swap(true, Relaxed) {
        return;
    }
    mark(0);
    if splash_is_up() {
        std::thread::spawn(|| {
            let done = std::process::Command::new("plymouth").args(["quit", "--retain-splash"]).status();
            info!("reveal: the splash has gone ({done:?})");
        });
    }
}

/// The desktop window has committed a buffer.
pub(crate) fn note_shell_commit() {
    if LIVE.load(Relaxed) {
        core().painted.get_or_insert_with(anim::now);
    }
}

/// `ShellReady {surface: "desktop"|"overlay"}`, on the Echo thread.
pub fn shell_ready(body: &Value) -> Result<Value, String> {
    let surface = body.get("surface").and_then(Value::as_str).unwrap_or_default();
    let mut core = core();
    match surface {
        "desktop" => core.desktop = true,
        "overlay" => core.overlay = true,
        other => return Err(format!("ShellReady: surface must be desktop or overlay, not {other:?}")),
    }
    Ok(json!({ "ok": true }))
}

/// `Closing {action}`: going down, or (`null`) not after all.
pub fn on_closing(body: &Value) {
    let going = body.get("action").and_then(Value::as_str).is_some();
    ASKED.store(if going { 1 } else { 2 }, Relaxed);
}

/// For the suites (`GetRevealState`).
pub fn state_json() -> Value {
    let core = core();
    json!({
        "stage": core.name(),
        "desktop": core.desktop,
        "overlay": core.overlay,
        "why": core.why,
        "times": times_json(),
    })
}

/// This frame's picture over everything else.
pub fn look(screen: Size<i32, Physical>) -> Option<Look> {
    let now = anim::now();
    let mut core = core();
    // The loop starts with the first frame drawn, however long the graphics
    // took to start: that frame is the one the splash stopped on.
    if !DRAWN.swap(true, Relaxed) {
        if let Stage::Hold { since } = &mut core.stage {
            *since = now;
        }
    }
    core.look(now, screen)
}

/// Whether `look` has anything to say.
pub fn live() -> bool {
    LIVE.load(Relaxed)
}

/// The shader did not compile: there is no picture to hold.
pub fn give_up() {
    let mut core = core();
    if core.stage != Stage::Done {
        core.stage = Stage::Done;
        core.why = "no shader";
        drop(core);
        LIVE.store(false, Relaxed);
        write_revealed();
    }
}

impl<BackendData: Backend> EvoState<BackendData> {
    /// Per event-loop pass.
    pub fn reveal_tick(&mut self) {
        match ASKED.swap(0, Relaxed) {
            1 => {
                core().close(anim::now(), How::from(&anim::settings()));
                LIVE.store(true, Relaxed);
                info!("reveal: closing");
            }
            2 => self.reopen(),
            _ => {}
        }
        if !live() {
            return;
        }
        let now = anim::now();
        if core().overstayed(now) {
            info!("reveal: still here, so the desktop comes back");
            self.reopen();
        }
        let ready = core().ready(now);
        if let Some(why) = ready {
            mark(1);
            info!("reveal: opening ({why})");
            self.start_opening(now, why);
        }
        if core().sound_due(now) {
            #[cfg(feature = "echo-ipc")]
            if let Err(e) = self.echo_service.read().play_sound_remote("boot") {
                tracing::debug!("reveal: no start-up sound: {e:#}");
            } else {
                sound_lead::learn();
            }
        }
        if core().finish(now) {
            mark(2);
            write_revealed();
            info!("reveal: done {}", times_json());
        }
        if core().stage == Stage::Done {
            LIVE.store(false, Relaxed);
        }
    }

    fn reopen(&mut self) {
        if matches!(core().stage, Stage::Closing { .. }) {
            self.start_opening(anim::now(), "the shutdown did not happen");
        }
    }

    fn start_opening(&mut self, now: Duration, why: &'static str) {
        let settings = anim::settings();
        let how = How::from(&settings);
        core().open(now, how, why);
        let back = matches!(core().stage, Stage::Opening { back: true, .. });
        write_revealed();
        let Some(How::Motion(k)) = how else { return };
        // Locked from the start: the ring opens on the lock page, which moves
        // for itself.
        if super::lock::drawing_locked() {
            return;
        }
        let film = if back { Duration::ZERO } else { reveal::CURTAIN };
        let opens = now + (reveal::LEAD_IN + film).mul_f64(k);
        let centre = self.output_centre();
        let shader = bloom::available();
        for window in self.space.elements().cloned().collect::<Vec<_>>() {
            if !window.alive() {
                continue;
            }
            if window.is_overlay() {
                window.start_animation(WindowAnim::new(AnimKind::Clear, bars(opens, k)));
            } else if window.is_shell() || window.has_opened() {
                if let Some(pose) = clear::transform(&settings, opens, centre) {
                    let fx = if shader { BloomFx::clear(&settings, opens, window.frame_radii()) } else { None };
                    window.start_animation(WindowAnim::new(AnimKind::Clear, pose).with_bloom(fx));
                }
            }
        }
    }
}

/// The strip and the launch bar, rising into place as the ring reaches them.
fn bars(opens: Duration, k: f64) -> TransformAnim {
    let start = opens + BARS_AFTER.mul_f64(k);
    let timing = Timing::curve(BARS.mul_f64(k), EXPO_OUT);
    TransformAnim {
        origin: Origin::Frame(0.5, 0.5),
        scale: Animation::fixed(Vec2::splat(1.0)),
        offset: Animation::new(Vec2 { x: 0.0, y: BARS_RISE_PX }, Vec2::splat(0.0), start, timing),
        alpha: Animation::new(0.0, 1.0, start, timing),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen() -> Size<i32, Physical> {
        (1280, 800).into()
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn held() -> Core {
        let mut c = Core::new();
        c.hold(ms(1000));
        c
    }

    #[test]
    fn it_opens_only_when_both_halves_of_the_shell_have_painted() {
        let mut c = held();
        assert_eq!(c.ready(ms(1100)), None);
        c.painted = Some(ms(2000));
        c.desktop = true;
        assert_eq!(c.ready(ms(2500)), None, "no bars yet");
        c.overlay = true;
        assert_eq!(c.ready(ms(2500)), Some("ready"));
    }

    #[test]
    fn a_shell_that_never_reports_does_not_hold_the_screen() {
        let mut c = held();
        assert_eq!(c.ready(ms(1000) + LIMIT - ms(1)), None);
        assert!(c.ready(ms(1000) + LIMIT).is_some());
        c.painted = Some(ms(3000));
        assert_eq!(c.ready(ms(3000) + PATIENCE - ms(1)), None);
        assert!(c.ready(ms(3000) + PATIENCE).is_some());
    }

    #[test]
    fn the_first_moving_frame_is_the_last_held_one() {
        let mut c = held();
        let now = ms(3210);
        let before = c.look(now, screen()).unwrap();
        c.open(now, Some(How::Motion(1.0)), "ready");
        assert_eq!(c.look(now, screen()).unwrap().pieces, before.pieces);
        assert_eq!(c.ready(now), None, "it opens once");
    }

    #[test]
    fn the_sound_is_asked_for_once_just_ahead_of_the_film() {
        let mut c = held();
        c.open(ms(2000), Some(How::Motion(1.0)), "ready");
        let film = ms(2000) + reveal::LEAD_IN;
        assert!(!c.sound_due(film - sound_lead::DEFAULT - ms(1)));
        assert!(c.sound_due(film - sound_lead::DEFAULT));
        assert!(!c.sound_due(film));
        let mut c = Core::new();
        c.close(ms(5000), Some(How::Motion(1.0)));
        c.open(ms(9000), Some(How::Motion(1.0)), "back");
        assert!(!c.sound_due(ms(60_000)), "not for a shutdown that did not happen");
    }

    #[test]
    fn it_ends_with_nothing_over_the_desktop() {
        let mut c = held();
        c.open(ms(2000), Some(How::Motion(1.0)), "ready");
        let end = ms(2000) + How::Motion(1.0).length(reveal::opening_secs());
        assert!(c.look(end - ms(1), screen()).unwrap().open > 0.99);
        assert_eq!(c.look(end, screen()), None);
        assert!(!c.finish(end - ms(1)));
        assert!(c.finish(end));
        assert_eq!(c.stage, Stage::Done);
    }

    #[test]
    fn reduced_fades_and_off_cuts() {
        let mut c = held();
        c.open(ms(2000), Some(How::Fade(ms(150))), "ready");
        let mid = c.look(ms(2075), screen()).unwrap();
        assert!((mid.alpha - 0.5).abs() < 0.01 && mid.open == 0.0 && mid.film.is_none());
        assert_eq!(c.look(ms(2150), screen()), None);
        let mut c = held();
        c.open(ms(2000), None, "ready");
        assert_eq!(c.look(ms(2000), screen()), None);
    }

    #[test]
    fn a_shutdown_runs_it_backwards_and_waits_on_the_shapes() {
        let mut c = Core::new();
        c.close(ms(5000), Some(How::Motion(1.0)));
        assert!(c.look(ms(5000), screen()).unwrap().open > 0.999, "from the whole desktop");
        let mut last = 1.1;
        for t in (0..900).step_by(20) {
            let open = c.look(ms(5000 + t), screen()).unwrap().open;
            assert!(open <= last);
            last = open;
        }
        let end = ms(5000) + How::Motion(1.0).length(reveal::closing_secs());
        let rest = c.look(end, screen()).unwrap();
        assert_eq!(rest, Look::hold(reveal::phase(Duration::ZERO)));
        assert!(c.look(end + ms(30_000), screen()).is_some(), "until the machine is off");
        assert!(!c.overstayed(end));
        assert!(c.overstayed(ms(5000) + CLOSING_LIMIT));
    }

    #[test]
    fn a_shutdown_that_fails_gives_the_desktop_back() {
        let mut c = Core::new();
        c.close(ms(5000), Some(How::Motion(1.0)));
        c.open(ms(60_000), Some(How::Motion(1.0)), "back");
        assert!(matches!(c.stage, Stage::Opening { .. }));
        assert_eq!(c.look(ms(70_000), screen()), None);
    }

    #[test]
    fn shell_ready_wants_to_know_which() {
        assert!(shell_ready(&json!({ "surface": "taskbar" })).is_err());
        assert!(shell_ready(&json!({})).is_err());
    }

    #[test]
    fn the_bars_wait_for_the_ring() {
        use smithay::utils::Rectangle;
        let a = bars(ms(1000), 1.0);
        let frame = Rectangle::new((0, 0).into(), (1280, 800).into());
        assert_eq!(a.sample(ms(0), frame).alpha, 0.0);
        assert_eq!(a.sample(ms(1300), frame).alpha, 0.0);
        assert!(a.sample(ms(1000) + BARS_AFTER + BARS, frame).is_identity());
    }
}
