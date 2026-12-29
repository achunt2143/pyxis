//! Peer authentication and method-call authorization for the Echo IPC bus.
//!
//! Caller identity comes from the kernel via `SO_PEERCRED` on the accepted
//! Unix-domain socket (`PeerIdentity::from_stream`) — never from client-supplied
//! headers or message bodies.

use anyhow::{Context, Result};
use serde_json::Value;
use tokio::net::UnixStream;

/// Privilege tier of a connected Unix-socket peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// Root (0), the Echo daemon's own UID, or a system account below 1000.
    /// Passes every check.
    Root,
    /// The shell: the session user (`session_user::session_user()`, `geckouser`
    /// 1000 unless the installer chose another). Passes every rule except
    /// [`AccessRule::RootOnly`] (process spawning, unscoped filesystem,
    /// reserved service registration).
    Shell,
    /// A human user who is not the session user (`1000..10_000`, not 1001).
    User,
    /// Sandboxed application process (`1001` or per-app UIDs `10_000..60_000`).
    App,
}

impl Tier {
    /// Root or Shell: what [`AccessRule::SystemOnly`] admits.
    pub fn is_privileged(self) -> bool {
        matches!(self, Tier::Root | Tier::Shell)
    }
}

/// Kernel-verified identity of a connected Echo peer (`SO_PEERCRED`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerIdentity {
    pub uid: u32,
    pub gid: u32,
    pub pid: u32,
    pub tier: Tier,
}

impl PeerIdentity {
    /// Reads `SO_PEERCRED` (`uid`, `gid`, `pid`) from an accepted Unix stream.
    pub fn from_stream(stream: &UnixStream) -> Result<Self> {
        let cred = stream
            .peer_cred()
            .context("read SO_PEERCRED from accepted Unix socket")?;
        let uid = cred.uid();
        let gid = cred.gid();
        let pid = cred.pid().and_then(|p| u32::try_from(p).ok()).unwrap_or(0);
        Ok(Self {
            uid,
            gid,
            pid,
            tier: classify_uid(uid),
        })
    }

    #[cfg(test)]
    pub(crate) fn for_test(uid: u32, tier: Tier) -> Self {
        Self {
            uid,
            gid: uid,
            pid: 1234,
            tier,
        }
    }
}

/// Classifies a peer UID using the current daemon's effective UID and the
/// session user's.
pub fn classify_uid(uid: u32) -> Tier {
    let daemon_uid = rustix::process::geteuid().as_raw();
    classify_uid_with_daemon(uid, daemon_uid)
}

/// [`classify_uid_with`] for the current session user.
pub fn classify_uid_with_daemon(uid: u32, daemon_uid: u32) -> Tier {
    classify_uid_with(uid, daemon_uid, crate::session_user::session_user().uid)
}

/// Classifies `uid` into [`Tier`] relative to `daemon_uid` and `shell_uid`
/// (the session user's):
/// - `Root`: `0`, `daemon_uid`, or a system account below `1000`
/// - `Shell`: `shell_uid` (never the daemon's own uid, never below 1000: the
///   session user is always a real user, see `session_user`)
/// - `User`: any other uid in `1000..10_000` except 1001
/// - `App`: `1001`, `10_000..60_000`, and anything else above (`nobody`,
///   65534, included): a uid nobody planned for gets the least.
pub fn classify_uid_with(uid: u32, daemon_uid: u32, shell_uid: u32) -> Tier {
    if uid == 0 || uid == daemon_uid || uid < 1000 {
        Tier::Root
    } else if uid == shell_uid {
        Tier::Shell
    } else if uid != 1001 && (1000..10_000).contains(&uid) {
        Tier::User
    } else {
        Tier::App
    }
}

/// Authorizes `org.pyxis.Echo.RegisterService` for `service_name`.
/// Only [`Tier::Root`] peers may claim an `org.pyxis.*` name (Evo runs as
/// root; the shell registers nothing).
pub fn check_service_registration(
    peer: &PeerIdentity,
    service_name: &str,
) -> std::result::Result<(), String> {
    let trimmed = service_name.trim();
    if trimmed.is_empty() {
        return Err("Service name cannot be empty".to_string());
    }
    if (trimmed.starts_with(crate::legacy_names::NEW_PREFIX)
        || trimmed.starts_with(crate::legacy_names::OLD_PREFIX))
        && peer.tier != Tier::Root {
        return Err(format!(
            "tier {:?} (uid={}, pid={}) may not register reserved service '{}'",
            peer.tier, peer.uid, peer.pid, trimmed
        ));
    }
    Ok(())
}

/// Method authorization requirement enforced for non-System peers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessRule {
    /// Allowed for any connected peer (public read-only / self-service call).
    Public,
    /// Requires the named Nova capability in the peer's app manifest/grants.
    Capability(&'static str),
    /// Requires all named Nova capabilities in the peer's app manifest/grants.
    All(&'static [&'static str]),
    /// Requires all of the first, or else the second alone.
    AllOr(&'static [&'static str], &'static str),
    /// One app alone, whatever others declare (Root and Shell pass, as ever).
    App(&'static str),
    /// Restricted to privileged peers: `Tier::Root` or `Tier::Shell`.
    SystemOnly,
    /// Restricted to `Tier::Root` (uid 0, the daemon's uid, system accounts).
    /// Not even the shell may call it.
    RootOnly,
}

/// Optional verified calling-app context resolved from kernel `SO_PEERCRED` PID
/// via `AppHost` -> `Nova` manifest grants.
#[derive(Debug, Clone, Copy, Default)]
pub struct AppCallContext<'a> {
    pub app_id: Option<&'a str>,
    pub granted_capabilities: Option<&'a [String]>,
}

const POWER_WRITE_CAPS: &[&str] = &["power", "settings:write"];

/// Canonical deny-by-default access rule table for `(destination, method)`.
/// Every `org.pyxis.*` service/method must be explicitly mapped; anything
/// unlisted inside `org.pyxis.*` defaults to [`AccessRule::SystemOnly`].
pub fn access_rule(destination: &str, method: &str) -> AccessRule {
    if destination.trim().is_empty() || method.trim().is_empty() {
        return AccessRule::SystemOnly;
    }

    match destination {
        "org.pyxis.Echo" => match method {
            "ListServices" | "GetServiceInfo" | "RegisterService" | "Ping" => AccessRule::Public,
            // Re-broadcasts whatever signal the caller names, so it is the
            // emit gate (signal_policy::may_emit) by another door: Evo and
            // echo-cli, both root, are its only callers.
            "EmitSignal" => AccessRule::RootOnly,
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.system" => match method {
            "getInfo" | "ping" | "listServices" => AccessRule::Public,
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.deviceInfo" => match method {
            "getOS"
            | "getKernel"
            | "getModel"
            | "getManufacturer"
            | "getHardware"
            | "getHostname"
            | "getMemoryInfo"
            | "getStorageInfo"
            | "getCPUInfo" => AccessRule::Public,
            // Restrict stable device identifiers (`getSerial`, `getUUID`) and unknown calls.
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.settings" => match method {
            "get" => AccessRule::Public,
            // Dumps every key, apps' own included: shell or `settings:write`.
            "getAll" => AccessRule::Capability("settings:write"),
            "set" | "delete" | "clear" | "reset" => AccessRule::Capability("settings:write"),
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.time" => match method {
            "getClock" | "listTimezones" | "getLocation" => AccessRule::Public,
            "setTimezone" => AccessRule::Capability("settings:write"),
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.power" => match method {
            "getBatteryStatus" | "getScreenBrightness" | "getScreenTimeout" => AccessRule::Public,
            "sleep" | "wake" | "setScreenBrightness" | "setScreenTimeout" => {
                AccessRule::Capability("power")
            }
            "shutdown" => AccessRule::All(POWER_WRITE_CAPS),
            // The Setup app too: it restarts into what it installed.
            "reboot" => AccessRule::AllOr(POWER_WRITE_CAPS, "system:setup"),
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.network" => match method {
            "getStatus" | "getType" | "getInterfaces" | "getIPAddress" | "getGateway"
            | "getDNS" | "scanWifi" => AccessRule::Capability("network:read"),
            "connectWifi" | "disconnectWifi" | "setInterfaceEnabled" | "setDNS"
            | "setHostname" => AccessRule::Capability("network:manage"),
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.audio" => match method {
            "getVolume"
            | "setVolume"
            | "setMute"
            | "listOutputs"
            | "setDefaultOutput"
            | "getInputVolume"
            | "setInputVolume"
            | "setInputMute"
            | "listInputs"
            | "setDefaultInput" => AccessRule::Capability("audio"),
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.media" => match method {
            "update" | "release" => AccessRule::Capability("media"),
            "getNowPlaying" | "command" => AccessRule::Capability("media:control"),
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.sound" => match method {
            "play" | "list" => AccessRule::Capability("audio"),
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.notification" => match method {
            "show" => AccessRule::Capability("notifications"),
            "list" | "close" | "closeAll" => AccessRule::Capability("notifications:manage"),
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.privilege" => match method {
            "Request" | "request" | "GetState" | "getState" | "Revoke" | "revoke" => {
                AccessRule::Public
            }
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.session" => match method {
            "getState" => AccessRule::Public,
            "switchUser" | "lock" | "logout" => AccessRule::Capability("settings:write"),
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.accounts" => match method {
            "list" | "create" | "delete" | "setPassword" | "setProfile" => {
                AccessRule::Capability("settings:write")
            }
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.setup" => match method {
            // getMode says only live/first-boot/installed and the version:
            // Bloom asks it at start to decide whether to open the installer.
            "getMode" => AccessRule::Public,
            "listDisks" | "listKeyboards" | "listLanguages" | "install" | "createAccount" => {
                AccessRule::Capability("system:setup")
            }
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.update" => match method {
            "getState" | "check" | "download" | "getHistory" | "setChannel" => {
                AccessRule::Capability("system:update")
            }
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.filesystem" => match method {
            "readDirectory" | "readFile" | "exists" | "stat" => {
                AccessRule::Capability("filesystem:read")
            }
            "writeFile"
            | "appendFile"
            | "deleteFile"
            | "deleteDirectory"
            | "createDirectory"
            | "copy"
            | "move"
            | "chmod" => AccessRule::Capability("filesystem:write"),
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.terminal" => match method {
            "Open" | "Write" | "Resize" | "Close" => AccessRule::Capability("terminal"),
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.installer" => match method {
            "ListAvailable" | "Inspect" | "ListInstalled" | "Install" | "Remove" => {
                AccessRule::Capability("appManager:install")
            }
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.appHost" => match method {
            "ListApps"
            | "ListRunningApps"
            | "GetAppState"
            | "ListSurfaceSessions"
            | "SubscribeAppLifecycle" => AccessRule::Capability("appManager:manage"),
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.nova" => match method {
            "List" | "GetInfo" | "GetAppIcon" => AccessRule::Public,
            "Launch" | "Close" | "Focus" => AccessRule::Capability("appManager:manage"),
            "GetPermissions" | "SetPermission" => AccessRule::Capability("settings:write"),
            "OpenExternalBrowser" => AccessRule::Capability("browser"),
            // The addresses people open: nobody's business but the browser's.
            "TakeBrowserUrls" => AccessRule::App("org.pyxis.browser"),
            _ => AccessRule::SystemOnly,
        },
        "org.pyxis.evo" => match method {
            "GetOutputs" | "GetAnimationState" => AccessRule::Public,
            "SetOutputConfig" | "SetAnimationSettings" => AccessRule::Capability("settings:write"),
            _ => AccessRule::SystemOnly,
        },
        // Runs commands as root: Root only, every method.
        "org.pyxis.process" => AccessRule::RootOnly,
        // Any other/unknown `org.pyxis.*` interface stays SystemOnly (Root or Shell).
        dest if dest.starts_with("org.pyxis.") => AccessRule::SystemOnly,
        // Third-party companion services (e.g. `com.example.clock.service`).
        _ => AccessRule::Public,
    }
}

fn has_capability(caps: Option<&[String]>, required: &str) -> bool {
    caps.is_some_and(|list| list.iter().any(|c| c == required))
}

fn check_body_confinement(
    peer: &PeerIdentity,
    destination: &str,
    method: &str,
    body: &Value,
    ctx: AppCallContext<'_>,
) -> std::result::Result<(), String> {
    if destination == "org.pyxis.filesystem" {
        // Only Root may run unconfined (unscoped) filesystem calls.
        let scope = body
            .get("scope")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                format!(
                    "tier {:?} must supply a filesystem scope for {}.{}",
                    peer.tier, destination, method
                )
            })?;
        match scope {
            "user" => {
                if !has_capability(ctx.granted_capabilities, "filesystem:user") {
                    return Err(format!(
                        "tier {:?} lacks 'filesystem:user' for user filesystem scope",
                        peer.tier
                    ));
                }
            }
            "system" => {
                if !has_capability(ctx.granted_capabilities, "filesystem:system") {
                    return Err(format!(
                        "tier {:?} lacks 'filesystem:system' for system filesystem scope",
                        peer.tier
                    ));
                }
                if crate::services::filesystem::scope::WRITES.contains(&method) {
                    let caller = ctx.app_id.ok_or_else(|| {
                        "elevated system filesystem writes require an identified app session"
                            .to_string()
                    })?;
                    let claimed = body
                        .get("appId")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if claimed != caller {
                        return Err(format!(
                            "app '{}' may not claim appId '{}' on elevated system write",
                            caller, claimed
                        ));
                    }
                }
            }
            other => {
                let Some(target_app) = other.strip_prefix("app:") else {
                    return Err(format!("invalid filesystem scope '{}'", scope));
                };
                if target_app.is_empty() {
                    return Err("empty app filesystem scope".to_string());
                }
                if ctx.app_id != Some(target_app)
                    && !has_capability(ctx.granted_capabilities, "filesystem:apps")
                {
                    return Err(format!(
                        "peer (app={:?}) lacks 'filesystem:apps' for scope '{}'",
                        ctx.app_id, scope
                    ));
                }
            }
        }
    } else if destination == "org.pyxis.privilege"
        && matches!(method, "Request" | "request" | "Revoke" | "revoke")
    {
        if !has_capability(ctx.granted_capabilities, "windows:manage") {
            if let Some(caller) = ctx.app_id {
                let claimed = body
                    .get("appId")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .unwrap_or("");
                if claimed.is_empty() || claimed != caller {
                    return Err(format!(
                        "app '{}' may only invoke privilege.{} for its own appId (got '{}')",
                        caller, method, claimed
                    ));
                }
            } else {
                // The caller's app id did not resolve: it may not act for anyone.
                return Err(format!(
                    "tier {:?} with no resolved app may not invoke privilege.{}",
                    peer.tier, method
                ));
            }
        }
    } else if destination == "org.pyxis.media" && matches!(method, "update" | "release") {
        // A player is itself and nobody else: the id it publishes under is
        // what the shell names, and where commands are delivered.
        let claimed = body.get("appId").and_then(Value::as_str).unwrap_or("");
        match ctx.app_id {
            Some(caller) if claimed == caller => {}
            caller => {
                return Err(format!(
                    "app {:?} may only publish media under its own appId (got '{}')",
                    caller, claimed
                ));
            }
        }
    } else if destination == "org.pyxis.notification"
        && method == "show"
        && !has_capability(ctx.granted_capabilities, "notifications:manage")
    {
        if let Some(caller) = ctx.app_id {
            if let Some(claimed) = body
                .get("appId")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if claimed != caller {
                    return Err(format!(
                        "app '{}' may not spoof notification appId '{}'",
                        caller, claimed
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Authorizes an incoming `MethodCall` for `(destination, method)` with an
/// explicit [`AppCallContext`] (resolved manifest grants + app identity) and
/// optional request `body` for scope/identity confinement.
pub fn check_method_call_with_context(
    peer: &PeerIdentity,
    destination: &str,
    method: &str,
    body: Option<&Value>,
    ctx: AppCallContext<'_>,
) -> std::result::Result<(), String> {
    if peer.tier == Tier::Root {
        return Ok(());
    }

    let rule = access_rule(destination, method);
    if peer.tier == Tier::Shell {
        if rule == AccessRule::RootOnly {
            return Err(format!(
                "tier {:?} may not invoke {}.{} (root only)",
                peer.tier, destination, method
            ));
        }
        if destination == "org.pyxis.filesystem" {
            let scoped = body
                .and_then(|b| b.get("scope"))
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty());
            if !scoped {
                return Err(format!(
                    "tier {:?} must supply a filesystem scope for {}.{}",
                    peer.tier, destination, method
                ));
            }
        }
        return Ok(());
    }

    match rule {
        AccessRule::Public => {}
        AccessRule::Capability(cap) => {
            if !has_capability(ctx.granted_capabilities, cap) {
                return Err(format!(
                    "tier {:?} (app={:?}) lacks capability '{}' for {}.{}",
                    peer.tier, ctx.app_id, cap, destination, method
                ));
            }
        }
        AccessRule::App(only) => {
            if ctx.app_id.map(crate::services::Nova::normalize_app_id) != Some(only) {
                return Err(format!(
                    "tier {:?} (app={:?}) may not invoke {}.{}, which is '{}' alone",
                    peer.tier, ctx.app_id, destination, method, only
                ));
            }
        }
        AccessRule::AllOr(_, alone) if has_capability(ctx.granted_capabilities, alone) => {}
        AccessRule::All(caps) | AccessRule::AllOr(caps, _) => {
            for cap in caps {
                if !has_capability(ctx.granted_capabilities, cap) {
                    return Err(format!(
                        "tier {:?} (app={:?}) lacks capability '{}' for {}.{}",
                        peer.tier, ctx.app_id, cap, destination, method
                    ));
                }
            }
        }
        AccessRule::SystemOnly | AccessRule::RootOnly => {
            return Err(format!(
                "tier {:?} may not invoke {}.{}",
                peer.tier, destination, method
            ));
        }
    }

    let none = Value::Null;
    check_body_confinement(peer, destination, method, body.unwrap_or(&none), ctx)?;
    Ok(())
}

/// Authorizes an incoming `MethodCall` for `(destination, method)` against the
/// connection's kernel-authenticated [`PeerIdentity`] with no app manifest grants.
pub fn check_method_call(
    peer: &PeerIdentity,
    destination: &str,
    method: &str,
) -> std::result::Result<(), String> {
    check_method_call_with_context(peer, destination, method, None, AppCallContext::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uid_classification_matches_tier_ranges() {
        assert_eq!(classify_uid_with_daemon(0, 0), Tier::Root);
        assert_eq!(classify_uid_with_daemon(1000, 0), Tier::Shell);
        assert_eq!(classify_uid_with_daemon(1001, 0), Tier::App);
        assert_eq!(classify_uid_with_daemon(1002, 0), Tier::User);
        assert_eq!(classify_uid_with_daemon(9999, 0), Tier::User);
        assert_eq!(classify_uid_with_daemon(10_000, 0), Tier::App);
        assert_eq!(classify_uid_with_daemon(59_999, 0), Tier::App);
        assert_eq!(classify_uid_with_daemon(60_000, 0), Tier::App);
        assert_eq!(classify_uid_with_daemon(65_534, 0), Tier::App);
        assert_eq!(classify_uid_with_daemon(999, 0), Tier::Root);
        assert_eq!(classify_uid_with_daemon(65534, 0), Tier::App);
        // Same UID as daemon itself is Root even if inside another range.
        assert_eq!(classify_uid_with_daemon(1005, 1005), Tier::Root);
    }

    #[test]
    fn the_shell_tier_follows_the_session_user() {
        use crate::session_user::{test_user, with_user};
        // The session user is the installer's first user, not geckouser.
        with_user(test_user("ada", 1002), || {
            assert_eq!(classify_uid_with_daemon(1002, 0), Tier::Shell);
            // geckouser's old uid is just another human user now.
            assert_eq!(classify_uid_with_daemon(1000, 0), Tier::User);
            assert_eq!(classify_uid_with_daemon(1003, 0), Tier::User);
            assert_eq!(classify_uid_with_daemon(1001, 0), Tier::App);
            assert_eq!(classify_uid_with_daemon(10_000, 0), Tier::App);
            assert_eq!(classify_uid_with_daemon(0, 0), Tier::Root);
            assert_eq!(classify_uid_with_daemon(999, 0), Tier::Root);
            // Never root, never the daemon's own uid.
            assert_eq!(classify_uid_with_daemon(1002, 1002), Tier::Root);
        });
        // And back to the default outside it.
        assert_eq!(classify_uid_with_daemon(1000, 0), Tier::Shell);
        assert_eq!(classify_uid_with_daemon(1002, 0), Tier::User);
        // The pure form, for any pair.
        assert_eq!(classify_uid_with(5000, 0, 5000), Tier::Shell);
        assert_eq!(classify_uid_with(1000, 0, 5000), Tier::User);
    }

    #[test]
    fn a_non_1000_session_user_passes_shell_rules_and_still_not_root_only() {
        use crate::session_user::{test_user, with_user};
        with_user(test_user("ada", 1002), || {
            let shell = PeerIdentity { uid: 1002, gid: 1002, pid: 1, tier: classify_uid_with_daemon(1002, 0) };
            let old = PeerIdentity { uid: 1000, gid: 1000, pid: 1, tier: classify_uid_with_daemon(1000, 0) };
            // The shell can do what the shell could; the former 1000 can not.
            assert!(check_method_call(&shell, "org.pyxis.evo", "SetOverlayRegion").is_ok());
            assert!(check_method_call(&old, "org.pyxis.evo", "SetOverlayRegion").is_err());
            assert!(check_method_call(&shell, "org.pyxis.process", "spawn").is_err());
            assert!(check_service_registration(&shell, "org.pyxis.evo").is_err());
        });
    }

    #[test]
    fn service_registration_blocks_reserved_prefix_for_non_system() {
        let sys = PeerIdentity::for_test(0, Tier::Root);
        let shell = PeerIdentity::for_test(1000, Tier::Shell);
        let user = PeerIdentity::for_test(1002, Tier::User);
        let app = PeerIdentity::for_test(1001, Tier::App);

        assert!(check_service_registration(&sys, "org.pyxis.evo").is_ok());
        assert!(check_service_registration(&shell, "org.pyxis.evo").is_err());
        assert!(check_service_registration(&shell, "com.example.custom").is_ok());
        assert!(check_service_registration(&app, "org.pyxis.evo").is_err());
        assert!(check_service_registration(&user, "org.pyxis.privilege").is_err());
        assert!(check_service_registration(&app, "com.example.custom").is_ok());
        assert!(check_service_registration(&sys, "  ").is_err());
    }

    #[test]
    fn method_call_enforces_tier_policy() {
        let sys = PeerIdentity::for_test(0, Tier::Root);
        let bloom = PeerIdentity::for_test(1000, Tier::Shell);
        let user = PeerIdentity::for_test(1002, Tier::User);
        let app = PeerIdentity::for_test(1001, Tier::App);

        // Root is allowed everywhere.
        for s in [&sys] {
            assert!(check_method_call(s, "org.pyxis.process", "spawn").is_ok());
            assert!(check_method_call_with_context(s, "org.pyxis.filesystem", "readFile", Some(&serde_json::json!({"path":"/etc/shadow"})), AppCallContext::default()).is_ok());
        }
        // The shell is allowed everything but the root-only set.
        for s in [&bloom] {
            assert!(check_method_call(s, "org.pyxis.process", "spawn").is_err());
            assert!(check_method_call(s, "org.pyxis.process", "kill").is_err());
            assert!(check_method_call_with_context(s, "org.pyxis.filesystem", "readFile", Some(&serde_json::json!({"path":"/etc/shadow"})), AppCallContext::default()).is_err());
            assert!(check_method_call_with_context(s, "org.pyxis.filesystem", "readFile", None, AppCallContext::default()).is_err());
            assert!(check_method_call_with_context(s, "org.pyxis.filesystem", "readFile", Some(&serde_json::json!({"scope":"user","path":"~"})), AppCallContext::default()).is_ok());
            assert!(check_method_call(s, "org.pyxis.evo", "SetOverlayFocus").is_ok());
            assert!(check_method_call(s, "org.pyxis.session", "lock").is_ok());
            assert!(check_method_call(s, "org.pyxis.settings", "getAll").is_ok());
            assert!(check_method_call(s, "org.pyxis.settings", "set").is_ok());
            assert!(check_method_call(s, "org.pyxis.privilege", "Authenticate").is_ok());
            assert!(check_method_call(s, "org.pyxis.power", "shutdown").is_ok());
            assert!(check_method_call(s, "org.pyxis.evo", "Lock").is_ok());
            assert!(check_method_call(s, "org.pyxis.terminal", "Open").is_ok());
            assert!(check_method_call(s, "org.pyxis.installer", "Install").is_ok());
            assert!(check_method_call(s, "org.pyxis.accounts", "create").is_ok());
        }

        // Ungranted App & User peers are blocked from privileged/system/capability-gated controls.
        for peer in [&app, &user] {
            assert!(check_method_call(peer, "org.pyxis.process", "spawn").is_err());
            assert!(check_method_call(peer, "org.pyxis.process", "kill").is_err());
            assert!(check_method_call(peer, "org.pyxis.power", "shutdown").is_err());
            assert!(check_method_call(peer, "org.pyxis.power", "reboot").is_err());
            assert!(check_method_call(peer, "org.pyxis.power", "sleep").is_err());
            assert!(check_method_call(peer, "org.pyxis.privilege", "Authenticate").is_err());
            assert!(check_method_call(peer, "org.pyxis.privilege", "authenticate").is_err());
            assert!(check_method_call(peer, "org.pyxis.privilege", "Dismiss").is_err());
            assert!(check_method_call(peer, "org.pyxis.privilege", "dismiss").is_err());
            assert!(check_method_call(peer, "org.pyxis.session", "unlock").is_err());
            assert!(check_method_call(peer, "org.pyxis.session", "lock").is_err());
            assert!(check_method_call(peer, "org.pyxis.session", "logout").is_err());
            assert!(check_method_call(peer, "org.pyxis.session", "switchUser").is_err());
            assert!(check_method_call(peer, "org.pyxis.Echo", "EmitSignal").is_err());
            assert!(check_method_call(peer, "org.pyxis.appHost", "LaunchApp").is_err());
            assert!(check_method_call(peer, "org.pyxis.appHost", "ListRunningApps").is_err());
            assert!(check_method_call(peer, "org.pyxis.evo", "SetOverlayFocus").is_err());
            assert!(check_method_call(peer, "org.pyxis.evo", "SetOutputConfig").is_err());
            assert!(check_method_call(peer, "org.pyxis.evo", "SetAnimationSettings").is_err());
            assert!(check_method_call(peer, "org.pyxis.nova", "Install").is_err());
            assert!(check_method_call(peer, "org.pyxis.nova", "Launch").is_err());
            assert!(check_method_call(peer, "org.pyxis.nova", "GetPermissions").is_err());
            assert!(check_method_call(peer, "org.pyxis.nova", "SetPermission").is_err());
            assert!(check_method_call(peer, "org.pyxis.nova", "OpenExternalBrowser").is_err());
            assert!(check_method_call(peer, "org.pyxis.accounts", "list").is_err());
            assert!(check_method_call(peer, "org.pyxis.accounts", "create").is_err());
            assert!(check_method_call(peer, "org.pyxis.installer", "ListAvailable").is_err());
            assert!(check_method_call(peer, "org.pyxis.installer", "Install").is_err());
            assert!(check_method_call(peer, "org.pyxis.terminal", "Open").is_err());
            assert!(check_method_call(peer, "org.pyxis.terminal", "Write").is_err());
            assert!(check_method_call(peer, "org.pyxis.settings", "set").is_err());
            assert!(check_method_call(peer, "org.pyxis.settings", "getAll").is_err());
            assert!(check_method_call(peer, "org.pyxis.settings", "reset").is_err());
            assert!(check_method_call(peer, "org.pyxis.time", "setTimezone").is_err());
            assert!(check_method_call(peer, "org.pyxis.notification", "show").is_err());
            assert!(check_method_call(peer, "org.pyxis.notification", "list").is_err());
            assert!(check_method_call(peer, "org.pyxis.network", "getStatus").is_err());
            assert!(check_method_call(peer, "org.pyxis.audio", "setVolume").is_err());
            assert!(check_method_call(peer, "org.pyxis.sound", "play").is_err());
            assert!(check_method_call(peer, "org.pyxis.deviceInfo", "getSerial").is_err());
            assert!(check_method_call(peer, "org.pyxis.deviceInfo", "getUUID").is_err());
            assert!(check_method_call(peer, "org.pyxis.filesystem", "readFile").is_err());
            assert!(check_method_call(peer, "org.pyxis.filesystem", "writeFile").is_err());
            assert!(check_method_call(peer, "org.pyxis.unknownService", "doWork").is_err());
        }

        // Public read/self-service & custom app-service calls remain permitted.
        for peer in [&app, &user] {
            assert!(check_method_call(peer, "org.pyxis.system", "getInfo").is_ok());
            assert!(check_method_call(peer, "org.pyxis.privilege", "GetState").is_ok());
            // An unidentified caller may not revoke (or request) for anyone.
            assert!(check_method_call(peer, "org.pyxis.privilege", "Revoke").is_err());
            assert!(check_method_call(peer, "org.pyxis.session", "getState").is_ok());
            assert!(check_method_call(peer, "org.pyxis.settings", "get").is_ok());
            assert!(check_method_call(peer, "org.pyxis.time", "getClock").is_ok());
            assert!(check_method_call(peer, "org.pyxis.nova", "List").is_ok());
            assert!(check_method_call(peer, "org.pyxis.nova", "GetInfo").is_ok());
            assert!(check_method_call(peer, "org.pyxis.nova", "GetAppIcon").is_ok());
            assert!(check_method_call(peer, "org.pyxis.evo", "GetOutputs").is_ok());
            assert!(check_method_call(peer, "org.pyxis.evo", "GetAnimationState").is_ok());
            assert!(check_method_call(peer, "org.pyxis.power", "getBatteryStatus").is_ok());
            assert!(check_method_call(peer, "org.pyxis.deviceInfo", "getOS").is_ok());
            assert!(check_method_call(peer, "com.example.custom", "ping").is_ok());
        }
    }

    #[test]
    fn only_root_may_emit_through_echo() {
        let shell = PeerIdentity { uid: 1000, gid: 1000, pid: 1, tier: classify_uid_with_daemon(1000, 0) };
        let root = PeerIdentity { uid: 0, gid: 0, pid: 1, tier: classify_uid_with_daemon(0, 0) };
        assert!(check_method_call(&shell, "org.pyxis.Echo", "EmitSignal").is_err());
        assert!(check_method_call(&root, "org.pyxis.Echo", "EmitSignal").is_ok());
    }

    #[test]
    fn unresolved_app_may_not_request_privilege() {
        let app = PeerIdentity::for_test(65534, Tier::App);
        let body = serde_json::json!({ "appId": "files" });
        for m in ["Request", "request", "Revoke", "revoke"] {
            assert!(check_method_call_with_context(&app, "org.pyxis.privilege", m, Some(&body), AppCallContext::default()).is_err());
        }
        let ctx = AppCallContext { app_id: Some("files"), granted_capabilities: None };
        assert!(check_method_call_with_context(&app, "org.pyxis.privilege", "Request", Some(&body), ctx).is_ok());
        let caps = vec!["settings:write".to_string()];
        let ctx = AppCallContext { app_id: Some("settings"), granted_capabilities: Some(&caps) };
        assert!(check_method_call_with_context(&app, "org.pyxis.settings", "getAll", None, ctx).is_ok());
        assert!(Tier::Shell.is_privileged() && Tier::Root.is_privileged() && !Tier::App.is_privileged());
    }

    #[test]
    fn only_the_browser_may_take_the_links_people_open() {
        let app = PeerIdentity::for_test(10001, Tier::App);
        let caps = vec!["browser".to_string()];
        let take = |id| {
            let ctx = AppCallContext { app_id: id, granted_capabilities: Some(&caps) };
            check_method_call_with_context(&app, "org.pyxis.nova", "TakeBrowserUrls", None, ctx)
        };
        assert!(take(Some("org.pyxis.browser")).is_ok());
        // Another app that may open links may not read them.
        assert!(take(Some("com.example.mail")).is_err());
        assert!(take(None).is_err());
    }

    #[test]
    fn granted_app_contexts_allow_manifest_calls_and_enforce_confinement() {
        let app = PeerIdentity::for_test(1001, Tier::App);
        let cap_vec = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();

        // Settings app (power, audio, network, settings:write)
        let settings_caps = cap_vec(&["power", "audio", "network:read", "network:manage", "settings:write"]);
        let settings_ctx = AppCallContext {
            app_id: Some("settings"),
            granted_capabilities: Some(&settings_caps),
        };
        assert!(check_method_call_with_context(&app, "org.pyxis.accounts", "list", None, settings_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.accounts", "create", None, settings_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.session", "switchUser", None, settings_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.evo", "SetOutputConfig", None, settings_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.evo", "SetAnimationSettings", None, settings_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.nova", "GetPermissions", None, settings_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.nova", "SetPermission", None, settings_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.settings", "set", None, settings_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.time", "setTimezone", None, settings_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.power", "shutdown", None, settings_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.audio", "setVolume", None, settings_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.network", "connectWifi", None, settings_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.terminal", "Open", None, settings_ctx).is_err());
        assert!(check_method_call_with_context(&app, "org.pyxis.installer", "Install", None, settings_ctx).is_err());
        // system:update is its own capability: Settings holds it only when its
        // manifest declares it, and nothing else grants the update methods.
        for m in ["getState", "check", "download", "getHistory", "setChannel"] {
            assert!(check_method_call_with_context(&app, "org.pyxis.update", m, None, settings_ctx).is_err(), "{m}");
        }
        let updater_caps = cap_vec(&["settings:write", "system:update"]);
        let updater_ctx = AppCallContext {
            app_id: Some("settings"),
            granted_capabilities: Some(&updater_caps),
        };
        for m in ["getState", "check", "download", "getHistory", "setChannel"] {
            assert!(check_method_call_with_context(&app, "org.pyxis.update", m, None, updater_ctx).is_ok(), "{m}");
        }
        assert!(check_method_call_with_context(&app, "org.pyxis.update", "nonsense", None, updater_ctx).is_err());

        // system:setup is likewise its own capability (the installer app only).
        assert!(check_method_call_with_context(&app, "org.pyxis.setup", "getMode", None, settings_ctx).is_ok());
        let setup_methods =
            ["listDisks", "listKeyboards", "listLanguages", "install", "createAccount"];
        for m in setup_methods {
            assert!(check_method_call_with_context(&app, "org.pyxis.setup", m, None, settings_ctx).is_err(), "{m}");
        }
        let setup_caps = cap_vec(&["system:setup"]);
        let setup_ctx = AppCallContext {
            app_id: Some("org.pyxis.setup"),
            granted_capabilities: Some(&setup_caps),
        };
        for m in setup_methods {
            assert!(check_method_call_with_context(&app, "org.pyxis.setup", m, None, setup_ctx).is_ok(), "{m}");
        }
        assert!(check_method_call_with_context(&app, "org.pyxis.setup", "nonsense", None, setup_ctx).is_err());
        assert!(check_method_call_with_context(&app, "org.pyxis.update", "getState", None, setup_ctx).is_err());

        // network:read alone reads but cannot join an access point or repoint DNS.
        let reader_caps = cap_vec(&["network:read"]);
        let reader_ctx = AppCallContext {
            app_id: Some("com.example.reader"),
            granted_capabilities: Some(&reader_caps),
        };
        for m in ["getStatus", "getType", "getInterfaces", "getIPAddress", "getGateway", "getDNS", "scanWifi"] {
            assert!(check_method_call_with_context(&app, "org.pyxis.network", m, None, reader_ctx).is_ok(), "{m}");
        }
        for m in ["connectWifi", "disconnectWifi", "setInterfaceEnabled", "setDNS", "setHostname"] {
            assert!(check_method_call_with_context(&app, "org.pyxis.network", m, None, reader_ctx).is_err(), "{m}");
        }
        // The old plain `network` grant (never produced by Nova now) covers neither tier.
        let legacy_caps = cap_vec(&["network"]);
        let legacy_ctx = AppCallContext {
            app_id: Some("com.example.legacy"),
            granted_capabilities: Some(&legacy_caps),
        };
        assert!(check_method_call_with_context(&app, "org.pyxis.network", "getStatus", None, legacy_ctx).is_err());
        assert!(check_method_call_with_context(&app, "org.pyxis.network", "setDNS", None, legacy_ctx).is_err());

        // Installer app (appManager:install, appManager:manage)
        let installer_caps = cap_vec(&["appManager:install", "appManager:manage"]);
        let installer_ctx = AppCallContext {
            app_id: Some("installer"),
            granted_capabilities: Some(&installer_caps),
        };
        assert!(check_method_call_with_context(&app, "org.pyxis.installer", "ListAvailable", None, installer_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.installer", "Install", None, installer_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.installer", "Remove", None, installer_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.nova", "Launch", None, installer_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.appHost", "ListRunningApps", None, installer_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.accounts", "list", None, installer_ctx).is_err());
        assert!(check_method_call_with_context(&app, "org.pyxis.terminal", "Open", None, installer_ctx).is_err());

        // Terminal app (terminal)
        let term_caps = cap_vec(&["terminal"]);
        let term_ctx = AppCallContext {
            app_id: Some("terminal"),
            granted_capabilities: Some(&term_caps),
        };
        assert!(check_method_call_with_context(&app, "org.pyxis.terminal", "Open", None, term_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.terminal", "Write", None, term_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.terminal", "Resize", None, term_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.terminal", "Close", None, term_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.installer", "Install", None, term_ctx).is_err());

        // Files app (filesystem:read, filesystem:write, filesystem:user, filesystem:system)
        let files_caps = cap_vec(&["filesystem:read", "filesystem:write", "filesystem:user", "filesystem:system"]);
        let files_ctx = AppCallContext {
            app_id: Some("files"),
            granted_capabilities: Some(&files_caps),
        };
        assert!(check_method_call_with_context(
            &app,
            "org.pyxis.filesystem",
            "readDirectory",
            Some(&serde_json::json!({ "scope": "user", "path": "~" })),
            files_ctx
        ).is_ok());
        assert!(check_method_call_with_context(
            &app,
            "org.pyxis.filesystem",
            "writeFile",
            Some(&serde_json::json!({ "scope": "system", "appId": "files", "path": "/etc/test" })),
            files_ctx
        ).is_ok());
        // Unscoped filesystem calls remain forbidden even for Files.
        assert!(check_method_call_with_context(
            &app,
            "org.pyxis.filesystem",
            "readFile",
            Some(&serde_json::json!({ "path": "/etc/shadow" })),
            files_ctx
        ).is_err());
        // Cannot access another app's data without filesystem:apps.
        assert!(check_method_call_with_context(
            &app,
            "org.pyxis.filesystem",
            "readFile",
            Some(&serde_json::json!({ "scope": "app:notes", "path": "~/notes.json" })),
            files_ctx
        ).is_err());

        // Third-party app (com.pyxis.hello): own data + notifications only.
        let hello_caps = cap_vec(&["filesystem:read", "filesystem:write", "notifications"]);
        let hello_ctx = AppCallContext {
            app_id: Some("com.pyxis.hello"),
            granted_capabilities: Some(&hello_caps),
        };
        assert!(check_method_call_with_context(
            &app,
            "org.pyxis.filesystem",
            "readFile",
            Some(&serde_json::json!({ "scope": "app:com.pyxis.hello", "path": "~/data.json" })),
            hello_ctx
        ).is_ok());
        assert!(check_method_call_with_context(
            &app,
            "org.pyxis.filesystem",
            "readFile",
            Some(&serde_json::json!({ "scope": "user", "path": "~" })),
            hello_ctx
        ).is_err());
        assert!(check_method_call_with_context(
            &app,
            "org.pyxis.filesystem",
            "readFile",
            Some(&serde_json::json!({ "scope": "system", "path": "/etc/passwd" })),
            hello_ctx
        ).is_err());
        assert!(check_method_call_with_context(
            &app,
            "org.pyxis.notification",
            "show",
            Some(&serde_json::json!({ "appId": "com.pyxis.hello", "title": "hi" })),
            hello_ctx
        ).is_ok());
        assert!(check_method_call_with_context(
            &app,
            "org.pyxis.notification",
            "show",
            Some(&serde_json::json!({ "appId": "settings", "title": "spoof" })),
            hello_ctx
        ).is_err());
        assert!(check_method_call_with_context(
            &app,
            "org.pyxis.privilege",
            "Revoke",
            Some(&serde_json::json!({ "appId": "files" })),
            hello_ctx
        ).is_err());
        assert!(check_method_call_with_context(
            &app,
            "org.pyxis.privilege",
            "Revoke",
            Some(&serde_json::json!({ "appId": "com.pyxis.hello" })),
            hello_ctx
        ).is_ok());
        // The Setup app restarts what it installed, with what its manifest declares.
        let setup_caps = cap_vec(&["system:setup", "power"]);
        let setup_ctx = AppCallContext { app_id: Some("org.pyxis.setup"), granted_capabilities: Some(&setup_caps) };
        assert!(check_method_call_with_context(&app, "org.pyxis.power", "reboot", None, setup_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.power", "shutdown", None, setup_ctx).is_err());
        // Power without settings:write never allows shutdown.
        let power_only = cap_vec(&["power"]);
        let power_ctx = AppCallContext {
            app_id: Some("com.example.power"),
            granted_capabilities: Some(&power_only),
        };
        assert!(check_method_call_with_context(&app, "org.pyxis.power", "sleep", None, power_ctx).is_ok());
        assert!(check_method_call_with_context(&app, "org.pyxis.power", "shutdown", None, power_ctx).is_err());
        assert!(check_method_call_with_context(&app, "org.pyxis.power", "reboot", None, power_ctx).is_err());
    }

    #[tokio::test]
    async fn peer_identity_reads_from_unix_stream_pair() {
        let (a, _b) = UnixStream::pair().unwrap();
        let peer = PeerIdentity::from_stream(&a).unwrap();
        assert_eq!(peer.uid, rustix::process::geteuid().as_raw());
        assert_eq!(peer.gid, rustix::process::getegid().as_raw());
        assert_eq!(peer.pid, std::process::id());
        assert_eq!(peer.tier, classify_uid(peer.uid));
    }

    #[test]
    fn an_app_publishes_media_only_as_itself_and_cannot_control_without_the_grant() {
        let peer = PeerIdentity { uid: 10_001, gid: 10_001, pid: 42, tier: Tier::App };
        let caps = vec!["media".to_string()];
        let call = |method: &str, body: serde_json::Value, app_id: Option<&str>| {
            let ctx = AppCallContext { app_id, granted_capabilities: Some(&caps) };
            check_method_call_with_context(&peer, "org.pyxis.media", method, Some(&body), ctx)
        };
        let mine = serde_json::json!({ "appId": "org.pyxis.jukie" });
        assert!(call("update", mine.clone(), Some("org.pyxis.jukie")).is_ok());
        assert!(call("release", mine.clone(), Some("org.pyxis.jukie")).is_ok());
        assert!(call("update", mine.clone(), Some("com.example.other")).is_err());
        assert!(call("update", mine.clone(), None).is_err());
        assert!(call("update", serde_json::json!({}), Some("org.pyxis.jukie")).is_err());
        assert!(call("getNowPlaying", mine.clone(), Some("org.pyxis.jukie")).is_err());
        assert!(call("command", mine, Some("org.pyxis.jukie")).is_err());
    }
}
