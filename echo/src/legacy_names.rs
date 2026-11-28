//! Compatibility for the pre-alpha-6 bus names (`org.geckoOS.*`).
//!
//! Alpha 6 renamed every Echo name to `org.pyxis.*` (decision D4). Clients on
//! the current image (the shell's vela bridge, scripts) still say
//! `org.geckoOS.*`, so Echo answers both through the end of the alphas (the
//! support is required through beta 1):
//!
//! 1. **Inbound**: [`rewrite_message`] turns an old name in a frame's
//!    destination, interface or `RegisterService` name into the new one the
//!    moment the frame is parsed, before routing and before any tier check, so
//!    `security.rs` and `signal_policy.rs` only ever see new names and an old
//!    name cannot dodge a rule. Registering either prefix stays Root-only.
//! 2. **Logging**: [`LegacyNames::observe`] logs each (peer uid, app, old name)
//!    once, and marks the connection legacy.
//! 3. **Signals**: a legacy connection also receives every `org.pyxis.*` signal
//!    under the old interface ([`legacy_copy`]); other connections hear only
//!    the new name. Replies go back unchanged.

use crate::message::Message;
use crate::security::PeerIdentity;
use dashmap::DashSet;

/// The retired reverse-DNS prefix (with its trailing dot).
pub const OLD_PREFIX: &str = "org.geckoOS.";
/// The current prefix.
pub const NEW_PREFIX: &str = "org.pyxis.";

/// `org.geckoOS.x` -> `org.pyxis.x`; `None` when `name` is not an old name.
pub fn upgrade_name(name: &str) -> Option<String> {
    name.strip_prefix(OLD_PREFIX).map(|rest| format!("{NEW_PREFIX}{rest}"))
}

/// `org.pyxis.x` -> `org.geckoOS.x`; `None` when `name` is not a new name.
pub fn downgrade_name(name: &str) -> Option<String> {
    name.strip_prefix(NEW_PREFIX).map(|rest| format!("{OLD_PREFIX}{rest}"))
}

/// Rewrites every old name `message` carries to the new one, in place, and
/// returns the old names found (for logging). Covers the header's destination
/// and interface and the `name` of `Echo.RegisterService`, which is the only
/// body field that names a bus service.
pub fn rewrite_message(message: &mut Message) -> Vec<String> {
    let mut found = Vec::new();
    for field in [&mut message.header.destination, &mut message.header.interface] {
        if let Some(new) = upgrade_name(field) {
            if !found.contains(field) {
                found.push(field.clone());
            }
            *field = new;
        }
    }
    if message.header.method == "RegisterService" {
        if let Some(name) = message.body.get_mut("name") {
            if let Some(old) = name.as_str().map(str::to_string) {
                if let Some(new) = upgrade_name(&old) {
                    if !found.contains(&old) {
                        found.push(old);
                    }
                    *name = serde_json::Value::String(new);
                }
            }
        }
    }
    found
}

/// The copy of a signal a legacy connection also gets, under the old
/// interface; `None` when the signal is not on a new-style interface.
pub fn legacy_copy(signal: &Message) -> Option<Message> {
    let mut copy = signal.clone();
    copy.header.interface = downgrade_name(&signal.header.interface)?;
    if let Some(old) = downgrade_name(&signal.header.destination) {
        copy.header.destination = old;
    }
    Some(copy)
}

/// Which connections spoke an old name, and which (peer, name) pairs have been
/// logged.
#[derive(Default)]
pub struct LegacyNames {
    connections: DashSet<String>,
    seen: DashSet<String>,
    logged: DashSet<String>,
}

impl LegacyNames {
    pub fn new() -> Self {
        Self::default()
    }

    /// Marks `connection_id` legacy and logs `old_name` once per peer
    /// identity (uid + app label, or pid when no app resolves). `app` is
    /// resolved lazily, only the first time a connection uses a name.
    /// Returns whether it logged.
    pub fn observe(
        &self,
        connection_id: &str,
        peer: Option<&PeerIdentity>,
        app: impl FnOnce() -> Option<String>,
        old_name: &str,
    ) -> bool {
        self.connections.insert(connection_id.to_string());
        if !self.seen.insert(format!("{connection_id}|{old_name}")) {
            return false;
        }
        let (uid, pid) = peer.map(|p| (p.uid.to_string(), p.pid)).unwrap_or(("?".into(), 0));
        let label = app().unwrap_or_else(|| format!("pid {pid}"));
        if !self.logged.insert(format!("{uid}|{label}|{old_name}")) {
            return false;
        }
        let new_name = upgrade_name(old_name).unwrap_or_else(|| old_name.to_string());
        tracing::warn!("legacy bus name {old_name} from uid {uid} ({label}); use {new_name}");
        true
    }

    pub fn is_legacy(&self, connection_id: &str) -> bool {
        self.connections.contains(connection_id)
    }

    /// Forgets a closed connection (its logged identities stay).
    pub fn forget(&self, connection_id: &str) {
        self.connections.remove(connection_id);
        let prefix = format!("{connection_id}|");
        self.seen.retain(|k| !k.starts_with(&prefix));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::{AppCallContext, Tier};

    fn peer(uid: u32, tier: Tier) -> PeerIdentity {
        PeerIdentity { uid, gid: uid, pid: 4242, tier }
    }

    fn call(dest: &str, method: &str, body: serde_json::Value) -> Message {
        Message::method_call(dest, dest, method, body).unwrap()
    }

    #[test]
    fn rewrites_destination_interface_and_registration() {
        let mut m = call("org.geckoOS.audio", "setVolume", serde_json::json!({}));
        let found = rewrite_message(&mut m);
        assert_eq!(found, vec!["org.geckoOS.audio".to_string()]);
        assert_eq!(m.header.destination, "org.pyxis.audio");
        assert_eq!(m.header.interface, "org.pyxis.audio");

        let mut r = call("org.geckoOS.Echo", "RegisterService", serde_json::json!({"name": "org.geckoOS.foo"}));
        let found = rewrite_message(&mut r);
        assert_eq!(found, vec!["org.geckoOS.Echo".to_string(), "org.geckoOS.foo".to_string()]);
        assert_eq!(r.header.destination, "org.pyxis.Echo");
        assert_eq!(r.body["name"], "org.pyxis.foo");
    }

    #[test]
    fn new_and_foreign_names_are_untouched() {
        let mut m = call("org.pyxis.audio", "x", serde_json::json!({}));
        assert!(rewrite_message(&mut m).is_empty());
        let mut f = call("org.geckoOSX.y", "x", serde_json::json!({}));
        assert!(rewrite_message(&mut f).is_empty());
        assert_eq!(f.header.destination, "org.geckoOSX.y");
    }

    #[test]
    fn policy_applies_to_the_rewritten_name() {
        // An App-tier caller naming an old RootOnly method is refused, because
        // the check sees the new name; root still passes.
        let mut m = call("org.geckoOS.process", "spawn", serde_json::json!({}));
        rewrite_message(&mut m);
        let check = |p: &PeerIdentity| {
            crate::security::check_method_call_with_context(
                p,
                &m.header.destination,
                &m.header.method,
                Some(&m.body),
                AppCallContext::default(),
            )
        };
        assert!(check(&peer(10001, Tier::App)).is_err());
        assert!(check(&peer(0, Tier::Root)).is_ok());
    }

    #[test]
    fn non_root_cannot_register_either_prefix() {
        let shell = peer(1000, Tier::Shell);
        assert!(crate::security::check_service_registration(&shell, "org.geckoOS.foo").is_err());
        assert!(crate::security::check_service_registration(&shell, "org.pyxis.foo").is_err());
        assert!(crate::security::check_service_registration(&shell, "com.example.foo").is_ok());
        assert!(crate::security::check_service_registration(&peer(0, Tier::Root), "org.geckoOS.foo").is_ok());
    }

    #[test]
    fn each_old_name_is_logged_once_per_peer() {
        let l = LegacyNames::new();
        let p = peer(1000, Tier::Shell);
        assert!(l.observe("c1", Some(&p), || Some("bloom".into()), "org.geckoOS.audio"));
        assert!(!l.observe("c1", Some(&p), || panic!("not resolved again"), "org.geckoOS.audio"));
        // a reconnect of the same app is the same peer identity
        assert!(!l.observe("c2", Some(&p), || Some("bloom".into()), "org.geckoOS.audio"));
        assert!(l.observe("c1", Some(&p), || Some("bloom".into()), "org.geckoOS.evo"));
        assert!(l.observe("c3", Some(&peer(10001, Tier::App)), || None, "org.geckoOS.audio"));
        assert!(l.is_legacy("c1") && l.is_legacy("c3"));
        assert!(!l.is_legacy("c9"));
        l.forget("c1");
        assert!(!l.is_legacy("c1"));
    }

    #[test]
    fn legacy_connection_hears_both_names_new_only_the_new() {
        let sig = Message::signal("org.pyxis.evo", "WindowCreated", serde_json::json!({})).unwrap();
        let copy = legacy_copy(&sig).expect("copy");
        assert_eq!(copy.header.interface, "org.geckoOS.evo");
        assert_eq!(sig.header.interface, "org.pyxis.evo");
        let l = LegacyNames::new();
        l.observe("old", None, || None, "org.geckoOS.evo");
        let deliver = |conn: &str| {
            let mut got = vec![sig.header.interface.clone()];
            if l.is_legacy(conn) {
                got.extend(legacy_copy(&sig).map(|c| c.header.interface));
            }
            got
        };
        assert_eq!(deliver("old"), vec!["org.pyxis.evo", "org.geckoOS.evo"]);
        assert_eq!(deliver("new"), vec!["org.pyxis.evo"]);
        assert!(legacy_copy(&Message::signal("com.x", "S", serde_json::json!({})).unwrap()).is_none());
    }
}
