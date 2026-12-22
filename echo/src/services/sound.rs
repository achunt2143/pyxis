//! System sounds: `play` a sound by name.
//!
//! Every component that makes a system sound goes through here: Bloom (via
//! the SDK), the power service (the shutdown sound), the notification store
//! (the notification sound), and Evo (the boot sound, window sounds). So there is
//! one place that knows where the files live and how they get played.
//!
//! A sound is a file `<name>.<ext>` in /usr/share/sounds/pyxis, staged by
//! sounds/install.sh. Desktop theme aliases live in stereo/. Playback is
//! `pw-play`, PipeWire's own player, which reads anything libsndfile does.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{anyhow, Result};

pub const SOUND_IFACE: &str = "org.pyxis.sound";
pub const SOUNDS_DIR: &str = "/usr/share/sounds/pyxis";

/// Tried in this order when a name has files in several formats.
const EXTENSIONS: &[&str] = &["wav", "ogg", "oga", "flac", "mp3"];


pub struct SoundService {
    dir: PathBuf,
}

impl SoundService {
    /// The sounds the image ships.
    pub fn system() -> Self {
        Self::with_dir(SOUNDS_DIR)
    }

    pub fn with_dir(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The file for `name`. A name is a plain word (`notification`,
    /// `low-battery`). No separators and no dots, because it becomes a path
    /// under the sounds directory and must not be able to leave it.
    pub fn resolve(&self, name: &str) -> Result<PathBuf> {
        let plain = !name.is_empty()
            && name.len() <= 64
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !plain {
            return Err(anyhow!("not a sound name: {name:?}"));
        }
        EXTENSIONS
            .iter()
            .map(|ext| self.dir.join(format!("{name}.{ext}")))
            .find(|path| path.is_file())
            .ok_or_else(|| anyhow!("no sound named {name:?} in {}", self.dir.display()))
    }

    /// Every sound available, by name.
    pub fn list(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let ext = path.extension()?.to_str()?;
                EXTENSIONS.contains(&ext).then(|| path.file_stem()?.to_str().map(str::to_owned))?
            })
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// Start playing `name`, and return as soon as the player is running.
    /// The player is reaped in the background. A muted sound has no player (pid 0).
    pub async fn play(&self, name: &str) -> Result<u32> {
        let path = self.resolve(name)?;
        let gain = playback_gain(name, |key| {
            super::SettingsService::get(key).ok()?.get("value").cloned()
        });
        if gain == 0.0 {
            return Ok(0);
        }
        let mut child = player(&path, gain, latency(name)).spawn().map_err(|e| anyhow!("pw-play: {e}"))?;
        let pid = child.id().unwrap_or(0);
        tokio::spawn(async move {
            let _ = child.wait().await;
        });
        Ok(pid)
    }

    /// Play `name` and wait for it to end, for at most `limit`. This is for
    /// the shutdown sound, which has to finish before the power goes. A sound
    /// that overruns is cut off, not waited for.
    pub async fn play_and_wait(&self, name: &str, limit: Duration) -> Result<()> {
        let path = self.resolve(name)?;
        let mut child = player(&path, 1.0, None).spawn().map_err(|e| anyhow!("pw-play: {e}"))?;
        match tokio::time::timeout(limit, child.wait()).await {
            Ok(status) => {
                status?;
                Ok(())
            }
            Err(_) => {
                let _ = child.kill().await;
                Ok(())
            }
        }
    }
}

/// How long the volume must have stood still before the tick.
const VOLUME_SETTLES: Duration = Duration::from_millis(160);

/// Counts volume changes; a tick belongs to the last of a run.
static VOLUME_CHANGES: AtomicU64 = AtomicU64::new(0);

/// A tick at the new level, once the volume has stopped moving: a dragged
/// slider sets it a dozen times a second.
pub fn volume_tick() {
    let mine = VOLUME_CHANGES.fetch_add(1, Ordering::Relaxed) + 1;
    tokio::spawn(async move {
        tokio::time::sleep(VOLUME_SETTLES).await;
        if VOLUME_CHANGES.load(Ordering::Relaxed) == mine {
            let _ = SoundService::system().play("click").await;
        }
    });
}

/// `program`, run as the session user when we are root (echo-daemon is),
/// with the session's runtime dir, where PipeWire's socket lives. PipeWire
/// runs as the session user, and nothing that talks to it (a decoder, a
/// volume query) has any business running as root.
pub(crate) fn as_session_user(program: &str) -> tokio::process::Command {
    // SAFETY: geteuid(2) takes no arguments and cannot fail.
    let root = unsafe { libc::geteuid() } == 0;
    // The session's runtime dir is where PipeWire's socket is.
    let shell = crate::session_user::session_user();
    let mut cmd = if root {
        let mut cmd = tokio::process::Command::new("setpriv");
        cmd.args([
            format!("--reuid={}", shell.uid),
            format!("--regid={}", shell.gid),
            "--clear-groups".to_string(),
            program.to_string(),
        ]);
        cmd
    } else {
        tokio::process::Command::new(program)
    };
    cmd.env("XDG_RUNTIME_DIR", shell.runtime_dir()).stdin(Stdio::null());
    cmd
}

// Apply per-stream gain so a quiet alert never changes another app's volume.
fn playback_gain(name: &str, read: impl Fn(&str) -> Option<serde_json::Value>) -> f64 {
    match name {
        "boot" if read("pyxis.sound.startupSound").and_then(|v| v.as_bool()) == Some(false) => 0.0,
        "boot" | "shutdown" => 1.0,
        // The lock, device and optional window cues are ambient feedback.
        // Notifications decide DND separately so critical ones still sound.
        n if (n.starts_with("window-") || n.starts_with("hw-") ||
              n.starts_with("battery-") || matches!(n, "screen-lock" | "screen-unlock" |
                  "success" | "low-battery" | "very-low-battery" | "power-plug"))
            && read("pyxis.dnd").and_then(|v| v.as_bool()) == Some(true) => 0.0,
        _ => {
            read("pyxis.sound.alertVolume")
                .and_then(|v| v.as_f64())
                .unwrap_or(100.0)
                .clamp(0.0, 100.0) / 100.0
        }
    }
}

/// The buffer to ask PipeWire for, in frames. `pw-play` asks for 100 ms,
/// which a cue that belongs to something moving (a window, the splash opening
/// into the desktop, a slider) can't spare: at the graph's
/// own quantum it is heard a buffer sooner, and nothing else playing is
/// disturbed. Everything else keeps the roomier default.
fn latency(name: &str) -> Option<&'static str> {
    (name.starts_with("window-") || matches!(name, "boot" | "click")).then_some("1024")
}

fn player(path: &Path, gain: f64, latency: Option<&str>) -> tokio::process::Command {
    let mut cmd = as_session_user("pw-play");
    if let Some(frames) = latency {
        cmd.args(["--latency", frames]);
    }
    if gain != 1.0 {
        cmd.arg("--volume").arg(gain.to_string());
    }
    cmd.arg(path).stdout(Stdio::null()).stderr(Stdio::null());
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_apply_only_to_the_intended_sounds() {
        use serde_json::json;
        let quiet = |key: &str| match key {
            "pyxis.sound.startupSound" => Some(json!(false)),
            "pyxis.sound.alertVolume" => Some(json!(25)),
            _ => None,
        };
        for name in ["notification", "error", "low-battery", "task", "success", "window-minimize", "hw-connected", "screen-unlock"] {
            assert_eq!(playback_gain(name, quiet), 0.25);
            assert_eq!(playback_gain(name, |_| Some(json!(0))), 0.0);
            assert_eq!(playback_gain(name, |_| None), 1.0);
        }
        assert_eq!(playback_gain("boot", quiet), 0.0);
        assert_eq!(playback_gain("boot", |_| None), 1.0);
        assert_eq!(playback_gain("shutdown", quiet), 1.0);
    }

    #[test]
    fn quiet_mode_suppresses_ambient_feedback_but_leaves_the_toast_policy_in_charge() {
        let dnd = |key: &str| (key == "pyxis.dnd").then(|| serde_json::json!(true));
        for name in ["window-restore", "hw-disconnected", "screen-lock", "success", "battery-done"] {
            assert_eq!(playback_gain(name, dnd), 0.0);
        }
        assert_eq!(playback_gain("notification", dnd), 1.0);
    }

    #[test]
    fn only_cues_timed_to_motion_ask_for_a_short_buffer() {
        let args = |name| -> Vec<String> {
            player(Path::new("x.wav"), 0.5, latency(name))
                .as_std()
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect()
        };
        assert!(args("window-minimize").join(" ").ends_with("--latency 1024 --volume 0.5 x.wav"));
        assert!(args("boot").contains(&"--latency".to_string()));
        assert!(!args("notification").contains(&"--latency".to_string()));
    }

    fn sounds(files: &[&str]) -> (tempfile::TempDir, SoundService) {
        let dir = tempfile::tempdir().unwrap();
        for file in files {
            std::fs::write(dir.path().join(file), b"x").unwrap();
        }
        let service = SoundService::with_dir(dir.path());
        (dir, service)
    }

    #[test]
    fn resolves_a_name_to_its_file_in_format_order() {
        let (_dir, service) = sounds(&["boot.mp3", "boot.wav", "error.mp3"]);
        assert!(service.resolve("boot").unwrap().ends_with("boot.wav"));
        assert!(service.resolve("error").unwrap().ends_with("error.mp3"));
    }

    #[test]
    fn a_name_cannot_leave_the_sounds_directory() {
        let (_dir, service) = sounds(&["boot.wav"]);
        for bad in ["../boot", "/etc/passwd", "boot.wav", "", "a/b", ".."] {
            assert!(service.resolve(bad).is_err(), "{bad:?} resolved");
        }
    }

    #[test]
    fn missing_sounds_say_so() {
        let (_dir, service) = sounds(&[]);
        let err = service.resolve("boot").unwrap_err().to_string();
        assert!(err.contains("no sound named"), "{err}");
    }

    #[test]
    fn lists_each_name_once_and_ignores_other_files() {
        let (_dir, service) = sounds(&["boot.mp3", "boot.wav", "notification.wav", "README.txt"]);
        assert_eq!(service.list(), vec!["boot", "notification"]);
    }
}
