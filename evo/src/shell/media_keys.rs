//! The keyboard's media and volume keys.
//!
//! Evo has them because Evo hears every key, whichever app is in front, and
//! while the screen is locked. It decides nothing: play and skip go to the
//! active player through Echo's `org.pyxis.media`, volume to
//! `org.pyxis.audio`. Neither is waited on.
//!
//! Volume repeats while held. Key repeat on Wayland is each client's own
//! business, so for a key Evo keeps to itself, Evo does the repeating.

use std::{
    cell::Cell,
    time::{Duration, Instant},
};

use serde_json::{json, Value};
use smithay::input::keyboard::{keysyms as xkb, Keysym};

use crate::{state::Backend, EvoState};

const MEDIA: &str = "org.pyxis.media";
const AUDIO: &str = "org.pyxis.audio";

/// How much one press changes the volume, in per cent.
const STEP: i64 = 5;
/// How long a volume key is held before it repeats, and how often then.
const REPEAT_AFTER: Duration = Duration::from_millis(400);
const REPEAT_EVERY: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MediaKey {
    /// The one key most keyboards have for both.
    PlayPause,
    Pause,
    Stop,
    Next,
    Previous,
    VolumeUp,
    VolumeDown,
    Mute,
    MicMute,
}

impl MediaKey {
    pub(crate) fn from_keysym(keysym: Keysym) -> Option<MediaKey> {
        Some(match keysym.raw() {
            xkb::KEY_XF86AudioPlay => MediaKey::PlayPause,
            xkb::KEY_XF86AudioPause => MediaKey::Pause,
            xkb::KEY_XF86AudioStop => MediaKey::Stop,
            xkb::KEY_XF86AudioNext => MediaKey::Next,
            xkb::KEY_XF86AudioPrev => MediaKey::Previous,
            xkb::KEY_XF86AudioRaiseVolume => MediaKey::VolumeUp,
            xkb::KEY_XF86AudioLowerVolume => MediaKey::VolumeDown,
            xkb::KEY_XF86AudioMute => MediaKey::Mute,
            xkb::KEY_XF86AudioMicMute => MediaKey::MicMute,
            _ => return None,
        })
    }

    /// The Echo call this key is: service, method, arguments.
    fn call(self) -> (&'static str, &'static str, Value) {
        let verb = |verb: &str| (MEDIA, "command", json!({ "verb": verb }));
        match self {
            MediaKey::PlayPause => verb("toggle"),
            MediaKey::Pause => verb("pause"),
            MediaKey::Stop => verb("stop"),
            MediaKey::Next => verb("next"),
            MediaKey::Previous => verb("previous"),
            MediaKey::VolumeUp => (AUDIO, "stepVolume", json!({ "step": STEP })),
            MediaKey::VolumeDown => (AUDIO, "stepVolume", json!({ "step": -STEP })),
            MediaKey::Mute => (AUDIO, "toggleMute", json!({})),
            MediaKey::MicMute => (AUDIO, "toggleInputMute", json!({})),
        }
    }

    fn repeats(self) -> bool {
        matches!(self, MediaKey::VolumeUp | MediaKey::VolumeDown)
    }
}

thread_local! {
    /// The volume key being held, and when it next counts as pressed.
    static HELD: Cell<Option<(MediaKey, Instant)>> = const { Cell::new(None) };
}

/// The held key, if it is due to repeat at `now`; it is then due again later.
fn due(held: &Cell<Option<(MediaKey, Instant)>>, now: Instant) -> Option<MediaKey> {
    let (key, at) = held.get()?;
    if now < at {
        return None;
    }
    held.set(Some((key, now + REPEAT_EVERY)));
    Some(key)
}

impl<BackendData: Backend> EvoState<BackendData> {
    pub(crate) fn media_key(&mut self, key: MediaKey, pressed: bool) {
        HELD.with(|held| {
            if pressed && key.repeats() {
                held.set(Some((key, Instant::now() + REPEAT_AFTER)));
            } else if !pressed && held.get().is_some_and(|(k, _)| k == key) {
                held.set(None);
            }
        });
        if pressed {
            self.send_media_key(key);
        }
    }

    /// Once a loop: repeat a volume key still held down.
    pub(crate) fn media_keys_tick(&mut self) {
        if let Some(key) = HELD.with(|held| due(held, Instant::now())) {
            self.send_media_key(key);
        }
    }

    fn send_media_key(&self, key: MediaKey) {
        let (service, method, body) = key.call();
        #[cfg(feature = "echo-ipc")]
        if let Err(e) = self.echo_service.read().media_key_remote(service, method, body) {
            tracing::debug!(?key, "media key not sent: {e}");
        }
        #[cfg(not(feature = "echo-ipc"))]
        tracing::debug!(?key, service, method, %body, "media key with no Echo to tell");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_ask_for_what_is_printed_on_them() {
        let call = |raw: u32| MediaKey::from_keysym(Keysym::new(raw)).map(MediaKey::call);
        assert_eq!(call(xkb::KEY_XF86AudioPlay), Some((MEDIA, "command", json!({ "verb": "toggle" }))));
        assert_eq!(call(xkb::KEY_XF86AudioNext), Some((MEDIA, "command", json!({ "verb": "next" }))));
        assert_eq!(call(xkb::KEY_XF86AudioLowerVolume), Some((AUDIO, "stepVolume", json!({ "step": -5 }))));
        assert_eq!(call(xkb::KEY_XF86AudioMute), Some((AUDIO, "toggleMute", json!({}))));
        assert_eq!(call(xkb::KEY_space), None);
    }

    #[test]
    fn a_held_volume_key_repeats_until_it_is_let_go() {
        let start = Instant::now();
        let held = Cell::new(Some((MediaKey::VolumeUp, start + REPEAT_AFTER)));
        assert_eq!(due(&held, start), None);
        assert_eq!(due(&held, start + REPEAT_AFTER), Some(MediaKey::VolumeUp));
        assert_eq!(due(&held, start + REPEAT_AFTER), None);
        assert_eq!(due(&held, start + REPEAT_AFTER + REPEAT_EVERY), Some(MediaKey::VolumeUp));
        held.set(None);
        assert_eq!(due(&held, start + Duration::from_secs(9)), None);
        assert!(!MediaKey::PlayPause.repeats() && !MediaKey::Mute.repeats());
    }
}
