//! Who may emit and who may hear a bus signal.
//!
//! Echo's socket is 0666, so any local process can connect. Signals used to go
//! to every connection and be accepted from any of them. The uid decides now:
//! uid 0, the daemon's own euid and the session user's uid (the shell) are privileged and
//! hear everything (the shell's bridge then filters per page, from
//! `BRIDGE_SIGNALS` in `PyxisBridgeParent.sys.mjs`); any other peer hears
//! only what `signal_rule` lets its app's declared permissions hear. Only root
//! (or the daemon's euid) may emit on an `org.pyxis.*` interface.
//!
//! `signal_rule` mirrors `BRIDGE_SIGNALS`; keep them in step.

/// What hearing a signal needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalRule {
    /// Any peer.
    Public,
    /// A peer whose app holds this capability.
    Capability(&'static str),
    /// As `Capability`, but only the app the signal's `appId` names.
    Addressed(&'static str),
    /// Root and the shell only (also: any `org.pyxis.*` signal not listed).
    Privileged,
}

pub const SYSTEM_PREFIX: &str = "org.pyxis.";

/// Root, the daemon's own user, or the shell (the session user's uid).
pub fn is_privileged_uid(uid: u32, daemon_uid: u32) -> bool {
    uid == 0 || uid == crate::session_user::session_user().uid || uid == daemon_uid
}

/// Root or the daemon's own user: the only legitimate emitters.
pub fn is_root_uid(uid: u32, daemon_uid: u32) -> bool {
    uid == 0 || uid == daemon_uid
}

/// May a peer with `uid` emit a signal on `interface`?
pub fn may_emit(uid: u32, daemon_uid: u32, interface: &str) -> bool {
    !interface.starts_with(SYSTEM_PREFIX) || is_root_uid(uid, daemon_uid)
}

pub fn signal_rule(interface: &str, signal: &str) -> SignalRule {
    use SignalRule::*;
    let Some(service) = interface.strip_prefix(SYSTEM_PREFIX) else {
        // Not a system interface: an external service's own signals.
        return Public;
    };
    match (service, signal) {
        ("notification", "NotificationShown" | "NotificationClosed") => {
            Capability("notifications:manage")
        }
        (
            "audio",
            "VolumeChanged" | "OutputChanged" | "InputVolumeChanged" | "InputChanged",
        ) => Capability("audio"),
        ("media", "NowPlayingChanged") => Capability("media:control"),
        ("media", "CommandRequested") => Addressed("media"),
        ("settings", "SettingChanged") => Public,
        ("time", "TimezoneChanged" | "ClockChanged") => Public,
        // What `network.getStatus` and `power.getBatteryStatus` answer.
        ("network", "StatusChanged") => Capability("network:read"),
        ("power", "BatteryChanged") => Public,
        ("session", "LockChanged" | "UnlockFailed") => Capability("windows:manage"),
        ("privilege", "PrivilegeRequested") => Capability("windows:manage"),
        ("privilege", "PrivilegeChanged") => Public,
        (
            "terminal",
            "TerminalOpened" | "TerminalOutput" | "TerminalStatus" | "TerminalClosed",
        ) => {
            Capability("terminal")
        }
        (
            "appHost",
            "AppStarting" | "AppRunning" | "AppSuspended" | "AppStopped" | "AppCrashed"
            | "AppSurfaceMapped" | "AppSurfaceUnmapped",
        ) => Capability("appManager:manage"),
        (
            "nova",
            "RegistryChanged" | "AppInstalled" | "AppUninstalled" | "AppLaunched"
            | "AppSuspended" | "AppResumed",
        ) => Capability("appManager:manage"),
        // Says only that a link waits; `TakeBrowserUrls` has the address.
        ("nova", "BrowserUrlsWaiting") => Capability("browser"),
        ("nova", "PermissionsChanged") => Capability("settings:write"),
        (
            "installer",
            "InstallStarted" | "InstallProgress" | "InstallCompleted" | "InstallFailed"
            | "RemoveCompleted" | "RemoveFailed",
        ) => Capability("appManager:install"),
        (
            "evo",
            "WindowCreated" | "WindowClosed" | "WindowMoved" | "WindowMovedToWorkspace"
            | "WindowFocusChanged" | "WindowMinimized" | "WindowMaximized"
            | "WindowFullscreen" | "ShortcutTriggered" | "OverlayFocusChanged"
            | "SwitcherChanged" | "MinimizeLanded" | "WorkspaceChanged"
            | "WorkspaceCreated" | "WorkspaceDeleted",
        ) => Capability("windows:manage"),
        ("evo", "OutputsChanged") => Capability("settings:write"),
        (
            "update",
            "UpdateAvailable" | "UpdateProgress" | "UpdateReady" | "UpdateRolledBack",
        ) => Capability("system:update"),
        ("setup", "SetupProgress" | "SetupFinished") => Capability("system:setup"),
        _ => Privileged,
    }
}

/// Decides delivery. `caps` is only called for a capability rule, and only for
/// an unprivileged peer; it returns that peer's app's permissions (empty when
/// no app resolves, which denies).
pub fn may_hear(
    rule: SignalRule,
    peer_uid: u32,
    daemon_uid: u32,
    caps: impl FnOnce() -> Vec<String>,
) -> bool {
    if is_privileged_uid(peer_uid, daemon_uid) {
        return true;
    }
    match rule {
        SignalRule::Public => true,
        SignalRule::Privileged => false,
        SignalRule::Capability(c) | SignalRule::Addressed(c) => caps().iter().any(|p| p == c),
    }
}

/// Whether an addressed signal is this peer's: root and the shell hear every
/// one, an app only those whose `appId` is its own. `true` for other rules.
pub fn is_addressee(
    rule: SignalRule,
    body: &serde_json::Value,
    peer_uid: u32,
    daemon_uid: u32,
    app_id: impl FnOnce() -> Option<String>,
) -> bool {
    if !matches!(rule, SignalRule::Addressed(_)) || is_privileged_uid(peer_uid, daemon_uid) {
        return true;
    }
    let named = body.get("appId").and_then(serde_json::Value::as_str);
    named.is_some() && app_id().as_deref() == named
}

/// Permissions of the app behind `pid`, resolved as method calls resolve them.
pub fn app_permissions_for_pid(pid: u32) -> Vec<String> {
    match crate::services::AppHost::global().app_id_for_pid(pid) {
        Some(id) => crate::services::Nova::global()
            .declared_permissions(crate::services::Nova::normalize_app_id(&id)),
        None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SignalRule::*;

    #[test]
    fn table_matches_bridge() {
        assert_eq!(signal_rule("org.pyxis.terminal", "TerminalOutput"), Capability("terminal"));
        assert_eq!(signal_rule("org.pyxis.notification", "NotificationShown"), Capability("notifications:manage"));
        assert_eq!(signal_rule("org.pyxis.settings", "SettingChanged"), Public);
        assert_eq!(signal_rule("org.pyxis.time", "TimezoneChanged"), Public);
        assert_eq!(signal_rule("org.pyxis.privilege", "PrivilegeChanged"), Public);
        assert_eq!(signal_rule("org.pyxis.privilege", "PrivilegeRequested"), Capability("windows:manage"));
        assert_eq!(signal_rule("org.pyxis.evo", "OutputsChanged"), Capability("settings:write"));
        assert_eq!(signal_rule("org.pyxis.nova", "PermissionsChanged"), Capability("settings:write"));
        assert_eq!(signal_rule("org.pyxis.installer", "InstallFailed"), Capability("appManager:install"));
        for s in ["UpdateAvailable", "UpdateProgress", "UpdateReady", "UpdateRolledBack"] {
            assert_eq!(signal_rule("org.pyxis.update", s), Capability("system:update"), "{s}");
        }
        assert_eq!(signal_rule("org.pyxis.update", "Nonsense"), Privileged);
        for s in ["SetupProgress", "SetupFinished"] {
            assert_eq!(signal_rule("org.pyxis.setup", s), Capability("system:setup"), "{s}");
        }
        assert_eq!(signal_rule("org.pyxis.setup", "Nonsense"), Privileged);
    }

    #[test]
    fn unlisted_system_signals_are_privileged() {
        assert_eq!(signal_rule("org.pyxis.Echo", "Shutdown"), Privileged);
        assert_eq!(signal_rule("org.pyxis.evo", "Nonsense"), Privileged);
        assert_eq!(signal_rule("org.pyxis.terminal", "constructor"), Privileged);
        assert_eq!(signal_rule("com.example.thing", "Anything"), Public);
    }

    #[test]
    fn emit_policy() {
        assert!(may_emit(0, 0, "org.pyxis.evo"));
        assert!(may_emit(500, 500, "org.pyxis.evo"));
        assert!(!may_emit(1000, 0, "org.pyxis.evo"));
        assert!(!may_emit(1001, 0, "org.pyxis.session"));
        assert!(may_emit(1001, 0, "com.example.app"));
    }

    #[test]
    fn privileged_peers_hear_everything() {
        for uid in [0u32, 1000, 777] {
            assert!(may_hear(Privileged, uid, 777, Vec::new));
            assert!(may_hear(Capability("terminal"), uid, 777, Vec::new));
        }
    }

    #[test]
    fn the_shell_is_the_session_user_not_uid_1000() {
        use crate::session_user::{test_user, with_user};
        with_user(test_user("ada", 1002), || {
            assert!(is_privileged_uid(1002, 777));
            assert!(!is_privileged_uid(1000, 777), "geckouser's old uid is an ordinary user now");
            assert!(may_hear(Privileged, 1002, 777, Vec::new));
            assert!(!may_hear(Privileged, 1000, 777, Vec::new));
            assert!(!may_emit(1002, 0, "org.pyxis.evo"));
        });
    }

    #[test]
    fn app_without_terminal_does_not_hear_terminal_output() {
        let rule = signal_rule("org.pyxis.terminal", "TerminalOutput");
        assert!(!may_hear(rule, 1001, 0, || vec!["audio".into()]));
        assert!(!may_hear(rule, 1001, 0, Vec::new));
        assert!(may_hear(rule, 1001, 0, || vec!["terminal".into()]));
        // public signals reach it, privileged ones never do
        assert!(may_hear(signal_rule("org.pyxis.time", "TimezoneChanged"), 1001, 0, Vec::new));
        assert!(!may_hear(signal_rule("org.pyxis.Echo", "Shutdown"), 1001, 0, || vec!["terminal".into()]));
    }

    #[test]
    fn caps_not_resolved_for_privileged_or_public() {
        let _ = may_hear(Capability("x"), 1000, 0, || panic!("resolved"));
        let _ = may_hear(Public, 1001, 0, || panic!("resolved"));
    }

    #[test]
    fn a_media_command_reaches_only_the_player_it_names() {
        let rule = signal_rule("org.pyxis.media", "CommandRequested");
        assert_eq!(rule, Addressed("media"));
        let body = serde_json::json!({ "appId": "org.pyxis.jukie", "verb": "pause" });
        let app = |id: &'static str| move || Some(id.to_string());
        assert!(is_addressee(rule, &body, 10_001, 0, app("org.pyxis.jukie")));
        assert!(!is_addressee(rule, &body, 10_002, 0, app("com.example.other")));
        assert!(!is_addressee(rule, &body, 10_002, 0, || None));
        assert!(!is_addressee(rule, &serde_json::json!({}), 10_002, 0, || None));
        assert!(is_addressee(rule, &body, 0, 0, || None), "root hears every one");
        // And the app still needs the capability.
        assert!(!may_hear(rule, 10_001, 0, Vec::new));
        assert_eq!(
            signal_rule("org.pyxis.media", "NowPlayingChanged"),
            Capability("media:control")
        );
    }
}
