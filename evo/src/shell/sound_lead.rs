//! How long this computer takes to start a sound, so that the start-up sound
//! begins with its picture.
//!
//! Evo asks for the sound ahead of the film. How far ahead differs: 45 ms in the
//! reference VM, about 0.2 s on the Galaxy Book2 tablet, whose sound chip has to
//! wake first. So each start measures it, from ALSA's own record of when the
//! sound chip began to play, and the next start uses that. The first start on a
//! computer has the VM's figure.

use std::{fs, path::Path, thread, time::Duration};

use crate::anim::reveal::LEAD_IN;

/// Milliseconds, as text. Lost or unreadable, the default is used again.
const KEPT: &str = "/var/lib/pyxis/sound-lead";
/// Asking for a sound to hearing it (measured on the reference VM, see
/// `sounds/README.md`).
pub(super) const DEFAULT: Duration = Duration::from_millis(45);
/// The boot sound is 5 s long, so it is still playing then.
const LOOK_AFTER: Duration = Duration::from_millis(1200);

/// How far ahead of the film to ask. Never more than `LEAD_IN`: the film is
/// not known to be coming before that.
pub(super) fn get() -> Duration {
    kept(Path::new(KEPT)).unwrap_or(DEFAULT)
}

/// The start-up sound has just been asked for: see when it began.
pub(super) fn learn() {
    let asked = monotonic();
    let spawned = thread::Builder::new().name("sound-lead".into()).spawn(move || {
        thread::sleep(LOOK_AFTER);
        // Nothing playing: the sound is switched off, or there is no sound card.
        let Some(took) = began(Path::new("/proc/asound"), asked) else { return };
        let next = settle(kept(Path::new(KEPT)), took);
        tracing::info!("reveal: the start-up sound took {} ms; next time it is asked for {} ms ahead", took.as_millis(), next.as_millis());
        if let Err(e) = fs::write(KEPT, next.as_millis().to_string()) {
            tracing::debug!("reveal: {KEPT}: {e}");
        }
    });
    if let Err(e) = spawned {
        tracing::debug!("reveal: {e}");
    }
}

fn kept(file: &Path) -> Option<Duration> {
    let ms = fs::read_to_string(file).ok()?.trim().parse().ok()?;
    Some(Duration::from_millis(ms).min(LEAD_IN))
}

/// Half way to the new figure, since one slow start says little about the next.
fn settle(kept: Option<Duration>, took: Duration) -> Duration {
    kept.map_or(took, |k| (k + took) / 2).clamp(Duration::ZERO, LEAD_IN)
}

/// How long after `asked` a sound card was heard. A card that was playing
/// already tells nothing.
fn began(asound: &Path, asked: Duration) -> Option<Duration> {
    let list = |dir: &Path, start: &str| -> Vec<std::path::PathBuf> {
        let entries = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
        entries.filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(start))).collect()
    };
    let mut found = None;
    for pcm in list(asound, "card").iter().flat_map(|card| list(card, "pcm")).filter(|p| p.to_string_lossy().ends_with('p')) {
        for sub in list(&pcm, "sub") {
            let read = |name| fs::read_to_string(sub.join(name)).unwrap_or_default();
            if let Some(at) = heard_at(&read("status"), &read("hw_params")) {
                let took = at.saturating_sub(asked);
                if at > asked && took < LOOK_AFTER {
                    found = Some(found.map_or(took, |f: Duration| f.min(took)));
                }
            }
        }
    }
    found
}

/// When the first sound came out: as the card started, plus what is kept
/// waiting in its buffer.
fn heard_at(status: &str, params: &str) -> Option<Duration> {
    let field = |text: &str, name: &str| {
        text.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.trim() == name).map(|(_, v)| v.trim().to_owned()))
    };
    if field(status, "state")? != "RUNNING" {
        return None;
    }
    let (secs, nanos) = field(status, "trigger_time")?.split_once('.').map(|(s, n)| (s.to_owned(), n.to_owned()))?;
    let started = Duration::new(secs.parse().ok()?, nanos.parse().ok()?);
    let waiting: f64 = field(status, "delay")?.parse::<i64>().ok()?.max(0) as f64;
    let rate: f64 = field(params, "rate")?.split_whitespace().next()?.parse().ok()?;
    Some(started + Duration::from_secs_f64(waiting / rate.max(1.0)))
}

/// The clock of ALSA's times.
fn monotonic() -> Duration {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `t` is a valid timespec to write to.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    // From the tablet, 2026-12-29.
    const STATUS: &str = "state: RUNNING\nowner_pid   : 1625\ntrigger_time: 18.737510719\ntstamp      : 20.849564728\ndelay       : 1729\navail       : 2111\n";
    const PARAMS: &str = "access: MMAP_INTERLEAVED\nformat: S16_LE\nrate: 48000 (48000/1)\nbuffer_size: 3840\n";

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn it_reads_when_the_card_was_heard() {
        assert_eq!(heard_at(STATUS, PARAMS).unwrap().as_millis(), 18_773);
        assert_eq!(heard_at("closed\n", "closed\n"), None);
        assert_eq!(heard_at(&STATUS.replace("RUNNING", "PREPARED"), PARAMS), None);
    }

    #[test]
    fn only_a_card_that_started_for_this_sound_counts() {
        let root = tempfile::tempdir().unwrap();
        let card = |name: &str, status: &str| {
            let dir = root.path().join(name).join("sub0");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("status"), status).unwrap();
            fs::write(dir.join("hw_params"), PARAMS).unwrap();
        };
        card("card0/pcm1c", STATUS);
        assert_eq!(began(root.path(), ms(18_565)), None, "a microphone");
        card("card0/pcm0p", STATUS);
        assert_eq!(began(root.path(), ms(18_565)).unwrap().as_millis(), 208);
        assert_eq!(began(root.path(), ms(19_000)), None, "playing before it was asked");
        assert_eq!(began(root.path(), ms(9_000)), None, "nothing to do with the asking");
    }

    #[test]
    fn it_settles_and_stays_within_what_can_be_asked_for() {
        assert_eq!(settle(None, ms(208)), ms(208));
        assert_eq!(settle(Some(ms(208)), ms(180)), ms(194));
        assert_eq!(settle(None, ms(900)), LEAD_IN);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("lead");
        assert_eq!(kept(&file), None);
        fs::write(&file, "208").unwrap();
        assert_eq!(kept(&file), Some(ms(208)));
        fs::write(&file, "99999\n").unwrap();
        assert_eq!(kept(&file), Some(LEAD_IN));
        fs::write(&file, "nonsense").unwrap();
        assert_eq!(kept(&file), None);
    }
}
