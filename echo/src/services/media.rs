//! Now playing and transport: who is playing, and the few things anything else
//! may ask that player to do.
//!
//! A player is an app. It says what it is playing with `update` and stops being
//! a player with `release` (or by exiting). The shell, media keys and the lock
//! screen read the active player with `getNowPlaying` and drive it with
//! `command`; the command reaches the player as `CommandRequested`, which
//! signal_policy delivers to that app alone.
//!
//! Who may do what is in security.rs: publishing needs `media`, reading and
//! commanding need the privileged `media:control`, and an app may only publish
//! under its own id. Everything a player says is drawn on other surfaces, so
//! it is bounded here: text is capped and stripped of control characters, and
//! artwork is a small `data:` image or nothing. A URL is refused: the shell
//! never fetches something an app chose.
//!
//! One player is active. A player that starts playing takes over, and the one
//! before it is told to pause. Position is not streamed: a player sends it when
//! something changes, and a reader extrapolates from `position`, `updatedAt`
//! and `rate`.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use serde_json::{json, Value};

pub const MEDIA_IFACE: &str = "org.pyxis.media";
pub const SIGNAL_NOW_PLAYING_CHANGED: &str = "NowPlayingChanged";
pub const SIGNAL_COMMAND_REQUESTED: &str = "CommandRequested";

/// The longest title, artist or album kept, in characters.
pub const MAX_TEXT: usize = 300;
/// The longest artwork `data:` URL kept, in bytes: a small cover, not a poster.
pub const MAX_ARTWORK: usize = 96 * 1024;

const ARTWORK_PREFIXES: &[&str] = &[
    "data:image/png;base64,",
    "data:image/jpeg;base64,",
    "data:image/webp;base64,",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Playing,
    Paused,
    Stopped,
}

/// Everything that can be asked of a player. A fixed list on purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verb {
    Play,
    Pause,
    Next,
    Previous,
    Seek,
    Stop,
}

impl Verb {
    fn parse(name: &str) -> Option<Verb> {
        Some(match name {
            "play" => Verb::Play,
            "pause" => Verb::Pause,
            "next" => Verb::Next,
            "previous" => Verb::Previous,
            "seek" => Verb::Seek,
            "stop" => Verb::Stop,
            _ => return None,
        })
    }
}

/// What one player last said.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    pub app_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artwork: Option<String>,
    /// Seconds.
    pub duration: Option<f64>,
    /// Seconds, as of `updated_at`.
    pub position: f64,
    pub rate: f64,
    pub status: Status,
    /// What this player will answer.
    pub can: Vec<Verb>,
    /// Milliseconds since the Unix epoch.
    pub updated_at: u64,
}

/// A command on its way to one player.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Command {
    pub app_id: String,
    pub verb: Verb,
    /// Seconds, for `seek`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<f64>,
}

/// What a call changed, for the caller to signal.
#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    pub changed: bool,
    pub commands: Vec<Command>,
}

#[derive(Default)]
pub struct MediaCenter {
    /// Each player, with when it last became the active one.
    players: HashMap<String, (NowPlaying, u64)>,
    active: Option<String>,
    turn: u64,
}

impl MediaCenter {
    pub fn global() -> &'static Mutex<MediaCenter> {
        static CENTER: OnceLock<Mutex<MediaCenter>> = OnceLock::new();
        CENTER.get_or_init(Default::default)
    }

    /// The active player, or null.
    pub fn now_playing(&self) -> Value {
        match self.active.as_ref().and_then(|id| self.players.get(id)) {
            Some((player, _)) => json!(player),
            None => Value::Null,
        }
    }

    /// A player says what it is playing. `body` replaces what it said before.
    pub fn update(&mut self, body: &Value, now_ms: u64) -> Result<Outcome> {
        let player = parse_player(body, now_ms)?;
        let app_id = player.app_id.clone();
        let was = self.players.get(&app_id).map(|(p, turn)| (p.status, *turn));
        let started =
            player.status == Status::Playing && was.map(|(s, _)| s) != Some(Status::Playing);

        let mut outcome = Outcome::default();
        let mut turn = was.map_or(0, |(_, turn)| turn);
        if started || self.active.is_none() {
            if let Some(previous) = self.active.as_ref().filter(|id| **id != app_id) {
                if let Some((other, _)) = self.players.get_mut(previous) {
                    if other.status == Status::Playing {
                        // Settle its position before marking it paused.
                        other.position = position_at(other, now_ms);
                        other.updated_at = now_ms;
                        other.status = Status::Paused;
                        outcome.commands.push(Command {
                            app_id: other.app_id.clone(),
                            verb: Verb::Pause,
                            position: None,
                        });
                    }
                }
            }
            self.turn += 1;
            turn = self.turn;
            self.active = Some(app_id.clone());
        }
        outcome.changed = self.active.as_deref() == Some(app_id.as_str());
        self.players.insert(app_id, (player, turn));
        Ok(outcome)
    }

    /// A player is gone. The most recently active of the others takes over.
    pub fn release(&mut self, app_id: &str) -> Outcome {
        if self.players.remove(app_id).is_none() {
            return Outcome::default();
        }
        if self.active.as_deref() != Some(app_id) {
            return Outcome::default();
        }
        self.active = self
            .players
            .iter()
            .max_by_key(|(_, (_, turn))| *turn)
            .map(|(id, _)| id.clone());
        Outcome { changed: true, commands: Vec::new() }
    }

    /// Ask the active player to do one thing. `toggle` becomes play or pause.
    pub fn command(&self, body: &Value) -> Result<Outcome> {
        let name = body
            .get("verb")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("command needs a `verb`"))?;
        let Some((player, _)) = self.active.as_ref().and_then(|id| self.players.get(id)) else {
            bail!("nothing is playing");
        };
        let verb = match name {
            "toggle" if player.status == Status::Playing => Verb::Pause,
            "toggle" => Verb::Play,
            other => Verb::parse(other).ok_or_else(|| {
                anyhow!("unknown verb: play, pause, toggle, next, previous, seek or stop")
            })?,
        };
        if !player.can.contains(&verb) {
            bail!("the player does not offer that");
        }
        let position = if verb == Verb::Seek {
            let wanted = seconds(body.get("position"))
                .ok_or_else(|| anyhow!("seek needs a `position` in seconds"))?;
            Some(player.duration.map_or(wanted, |d| wanted.min(d)))
        } else {
            None
        };
        Ok(Outcome {
            changed: false,
            commands: vec![Command { app_id: player.app_id.clone(), verb, position }],
        })
    }
}

/// Where a player is at `now_ms`.
fn position_at(player: &NowPlaying, now_ms: u64) -> f64 {
    if player.status != Status::Playing {
        return player.position;
    }
    let elapsed = now_ms.saturating_sub(player.updated_at) as f64 / 1000.0;
    let position = player.position + elapsed * player.rate;
    player.duration.map_or(position, |d| position.min(d))
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// A finite number of seconds, zero or more.
fn seconds(value: Option<&Value>) -> Option<f64> {
    value
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.0)
}

fn text(body: &Value, key: &str) -> String {
    body.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        // Control characters, and the marks that reorder surrounding text.
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(MAX_TEXT)
        .collect()
}

fn artwork(body: &Value) -> Option<String> {
    let url = body.get("artwork").and_then(Value::as_str)?;
    if url.len() > MAX_ARTWORK {
        return None;
    }
    let data = ARTWORK_PREFIXES
        .iter()
        .find_map(|prefix| url.strip_prefix(prefix))?;
    let base64 = data
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
    base64.then(|| url.to_string())
}

fn parse_player(body: &Value, now_ms: u64) -> Result<NowPlaying> {
    let app_id = body
        .get("appId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| anyhow!("update needs an `appId`"))?;
    let status = match body.get("status").and_then(Value::as_str) {
        Some("playing") => Status::Playing,
        Some("paused") => Status::Paused,
        Some("stopped") => Status::Stopped,
        _ => bail!("update needs a `status`: playing, paused or stopped"),
    };
    let title = text(body, "title");
    if title.is_empty() && status != Status::Stopped {
        bail!("update needs a `title`");
    }
    let mut can: Vec<Verb> = Vec::new();
    for name in body.get("can").and_then(Value::as_array).into_iter().flatten() {
        if let Some(verb) = name.as_str().and_then(Verb::parse) {
            if !can.contains(&verb) {
                can.push(verb);
            }
        }
    }
    let duration = seconds(body.get("duration")).filter(|d| *d > 0.0);
    let position = seconds(body.get("position")).unwrap_or(0.0);
    Ok(NowPlaying {
        app_id: app_id.to_string(),
        title,
        artist: text(body, "artist"),
        album: text(body, "album"),
        artwork: artwork(body),
        position: duration.map_or(position, |d| position.min(d)),
        duration,
        rate: body
            .get("rate")
            .and_then(Value::as_f64)
            .filter(|r| r.is_finite() && *r > 0.0 && *r <= 4.0)
            .unwrap_or(1.0),
        status,
        can,
        updated_at: now_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing(app: &str) -> Value {
        json!({
            "appId": app, "status": "playing", "title": "Song", "artist": "Band",
            "duration": 200, "position": 10,
            "can": ["play", "pause", "next", "previous", "seek"],
        })
    }

    fn with(mut body: Value, key: &str, value: Value) -> Value {
        body[key] = value;
        body
    }

    #[test]
    fn a_player_that_starts_becomes_the_active_one_and_pauses_the_last() {
        let mut center = MediaCenter::default();
        assert!(center.now_playing().is_null());
        assert!(center.update(&playing("jukie"), 1_000).unwrap().changed);

        let outcome = center.update(&playing("video"), 6_000).unwrap();
        assert_eq!(
            outcome.commands,
            vec![Command { app_id: "jukie".into(), verb: Verb::Pause, position: None }]
        );
        assert_eq!(center.now_playing()["appId"], "video");
        // The one taken over is recorded paused where it had got to.
        let jukie = &center.players["jukie"].0;
        assert_eq!(jukie.status, Status::Paused);
        assert_eq!(jukie.position, 15.0);
    }

    #[test]
    fn a_player_in_the_background_does_not_take_over_by_talking() {
        let mut center = MediaCenter::default();
        center.update(&playing("jukie"), 0).unwrap();
        let outcome = center
            .update(&with(playing("video"), "status", json!("paused")), 0)
            .unwrap();
        assert_eq!(outcome, Outcome::default());
        assert_eq!(center.now_playing()["appId"], "jukie");
    }

    #[test]
    fn releasing_the_active_player_hands_back_to_the_one_before() {
        let mut center = MediaCenter::default();
        for app in ["a", "b", "c"] {
            center.update(&playing(app), 0).unwrap();
        }
        assert!(center.release("c").changed);
        assert_eq!(center.now_playing()["appId"], "b");
        assert_eq!(center.release("a"), Outcome::default());
        assert!(center.release("b").changed);
        assert!(center.now_playing().is_null());
        assert_eq!(center.release("nobody"), Outcome::default());
    }

    #[test]
    fn commands_go_to_the_active_player_and_toggle_follows_its_state() {
        let mut center = MediaCenter::default();
        assert!(center.command(&json!({ "verb": "play" })).is_err());
        center.update(&playing("jukie"), 0).unwrap();
        let sent = |c: &MediaCenter, body: Value| c.command(&body).unwrap().commands.remove(0);
        assert_eq!(sent(&center, json!({ "verb": "toggle" })).verb, Verb::Pause);
        assert_eq!(sent(&center, json!({ "verb": "next" })).app_id, "jukie");
        assert_eq!(sent(&center, json!({ "verb": "seek", "position": 999 })).position, Some(200.0));
        center
            .update(&with(playing("jukie"), "status", json!("paused")), 0)
            .unwrap();
        assert_eq!(sent(&center, json!({ "verb": "toggle" })).verb, Verb::Play);
    }

    #[test]
    fn a_command_the_player_did_not_offer_is_refused() {
        let mut center = MediaCenter::default();
        center
            .update(&with(playing("radio"), "can", json!(["play", "pause", "eject"])), 0)
            .unwrap();
        assert_eq!(center.now_playing()["can"], json!(["play", "pause"]));
        for body in [
            json!({ "verb": "next" }),
            json!({ "verb": "eject" }),
            json!({ "verb": "seek", "position": 5 }),
            json!({}),
        ] {
            assert!(center.command(&body).is_err(), "{body}");
        }
    }

    #[test]
    fn seek_needs_a_sensible_position() {
        let mut center = MediaCenter::default();
        center.update(&playing("jukie"), 0).unwrap();
        for position in [json!(-1), json!("12"), Value::Null] {
            let body = json!({ "verb": "seek", "position": position });
            assert!(center.command(&body).is_err(), "{body}");
        }
    }

    #[test]
    fn what_a_player_says_is_bounded() {
        let mut center = MediaCenter::default();
        let body = json!({
            "appId": "x", "status": "playing",
            "title": format!("a\u{202e}b\n{}", "c".repeat(1000)),
            "artwork": "https://example.com/tracker.png",
            "rate": 100, "duration": -5, "position": -3,
        });
        center.update(&body, 0).unwrap();
        let now = center.now_playing();
        let title = now["title"].as_str().unwrap();
        assert!(title.starts_with("abc") && title.chars().count() == MAX_TEXT);
        assert!(now["artwork"].is_null() && now["duration"].is_null());
        assert_eq!(now["rate"], 1.0);
        assert_eq!(now["position"], 0.0);
    }

    #[test]
    fn artwork_is_a_small_data_image_or_nothing() {
        let art = |url: String| artwork(&json!({ "artwork": url }));
        assert!(art("data:image/png;base64,iVBORw0KGgo=".into()).is_some());
        for refused in [
            "data:image/svg+xml;base64,PHN2Zz4=".to_string(),
            "data:image/png;base64,\"><script>".to_string(),
            "file:///etc/passwd".to_string(),
            format!("data:image/png;base64,{}", "A".repeat(MAX_ARTWORK)),
        ] {
            assert!(art(refused).is_none());
        }
    }

    #[test]
    fn an_update_needs_an_app_a_status_and_a_title() {
        let mut center = MediaCenter::default();
        for body in [
            json!({ "status": "playing", "title": "t" }),
            json!({ "appId": "x", "title": "t" }),
            json!({ "appId": "x", "status": "playing" }),
        ] {
            assert!(center.update(&body, 0).is_err(), "{body}");
        }
        center
            .update(&json!({ "appId": "x", "status": "stopped" }), 0)
            .unwrap();
    }
}
