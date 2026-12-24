//! The session user: the account the shell runs as.
//!
//! The shell (Bloom in vela, PipeWire) runs as one ordinary user, and that
//! user's uid is the shell tier on Echo's bus (`security::Tier::Shell`). It
//! used to be the constant `geckouser`/1000. From Alpha 7 the installer
//! creates a real first user, so it is resolved:
//!
//! 1. `/var/lib/pyxis/session-user`, one line, a user name (written by the
//!    installer and first-boot setup), looked up in `/etc/passwd`;
//! 2. else `geckouser`, with the numbers from `/etc/passwd` when it is there
//!    and the image's (1000:1000, `/home/geckouser`) when not.
//!
//! A name only counts when it is a real user (`accounts`: uid 1000..9999, not
//! `pyxisapp`'s 1001, not `nobody`), so the file can never make root, the app
//! user or a per-app uid the shell. `system/libexec/session-user` is the shell
//! helper units use and applies the same rules; `session_user::tests` runs it
//! against the same fixtures.
//!
//! The answer is cached for the life of the process: the shell tier is read on
//! every connection and the file changes only at setup. [`reload`] re-reads it
//! (setup, tests). `PYXIS_ACCOUNTS_ROOT` moves `etc/passwd` and the file under
//! another directory and `PYXIS_SESSION_USER_FILE` names the file itself.
//! In unit tests [`session_user`] never reads the host: it answers the default
//! unless a test has set one with `with_user`.

use std::path::{Path, PathBuf};

use parking_lot::RwLock;

use crate::services::accounts::Users;

/// The user of an image with no `session-user` file.
pub const DEFAULT_NAME: &str = "geckouser";
pub const DEFAULT_UID: u32 = 1000;
pub const DEFAULT_GID: u32 = 1000;
pub const DEFAULT_HOME: &str = "/home/geckouser";

/// Where the installer writes the user's name.
pub const SESSION_USER_FILE: &str = "/var/lib/pyxis/session-user";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionUser {
    pub name: String,
    pub uid: u32,
    pub gid: u32,
    pub home: String,
}

impl SessionUser {
    /// `geckouser`, as the image ships it.
    pub fn default_user() -> Self {
        Self {
            name: DEFAULT_NAME.to_string(),
            uid: DEFAULT_UID,
            gid: DEFAULT_GID,
            home: DEFAULT_HOME.to_string(),
        }
    }

    /// The user's runtime dir: Evo's host socket, Echo's socket and the Pulse
    /// socket live here (mode 0711).
    pub fn runtime_dir(&self) -> String {
        format!("/run/user/{}", self.uid)
    }

    /// Evo's own Wayland socket: the session user's, mode 0600.
    pub fn host_socket(&self) -> String {
        format!("{}/wayland-0", self.runtime_dir())
    }

    /// Echo's socket directory, which apps reach through a link.
    pub fn echo_dir(&self) -> String {
        format!("{}/pyxis", self.runtime_dir())
    }

    /// `uid:gid`, as the shell unit's `PYXIS_SHELL_OWNER`.
    pub fn owner(&self) -> String {
        format!("{}:{}", self.uid, self.gid)
    }
}

static CACHE: RwLock<Option<SessionUser>> = RwLock::new(None);

#[cfg(test)]
thread_local! {
    static TEST_USER: std::cell::RefCell<Option<SessionUser>> = const { std::cell::RefCell::new(None) };
}

/// The session user, resolved once.
pub fn session_user() -> SessionUser {
    #[cfg(test)]
    {
        return TEST_USER.with(|u| u.borrow().clone()).unwrap_or_else(SessionUser::default_user);
    }
    #[cfg(not(test))]
    {
        if let Some(user) = CACHE.read().clone() {
            return user;
        }
        reload()
    }
}

/// Reads the file and `/etc/passwd` again and caches the answer.
pub fn reload() -> SessionUser {
    let users = Users::system();
    let file = std::env::var_os("PYXIS_SESSION_USER_FILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| users.root().join(SESSION_USER_FILE.trim_start_matches('/')));
    let user = resolve(&users, &file);
    *CACHE.write() = Some(user.clone());
    user
}

/// Whether `name` is the image's built-in account on a system that has a real
/// one. It has no password, so it must not be offered or accepted anywhere: its
/// name used to unlock the real user's screen.
pub fn is_retired_builtin(name: &str) -> bool {
    name == DEFAULT_NAME && session_user().name != DEFAULT_NAME
}

/// The rules, on any tree: `file` names the user, `users` is the passwd.
pub fn resolve(users: &Users, file: &Path) -> SessionUser {
    let named = std::fs::read_to_string(file).ok().and_then(|text| {
        let name = text.lines().next()?.trim().to_string();
        if name.is_empty() {
            return None;
        }
        match users.require_real(&name) {
            Ok(entry) => Some(entry),
            Err(e) => {
                tracing::warn!(
                    "session user: {} names '{}', which is not a usable user ({e}); using {DEFAULT_NAME}",
                    file.display(),
                    name
                );
                None
            }
        }
    });
    let entry = named.or_else(|| users.require_real(DEFAULT_NAME).ok());
    match entry {
        Some(e) => SessionUser { name: e.name, uid: e.uid, gid: e.gid, home: e.home },
        None => SessionUser::default_user(),
    }
}

/// Runs `f` with `user` as the session user, on this thread (unit tests).
#[cfg(test)]
pub(crate) fn with_user<R>(user: SessionUser, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<SessionUser>);
    impl Drop for Restore {
        fn drop(&mut self) {
            TEST_USER.with(|u| *u.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(TEST_USER.with(|u| u.borrow_mut().replace(user)));
    f()
}

/// A session user other than 1000, for tests of everything that used to
/// assume it.
#[cfg(test)]
pub(crate) fn test_user(name: &str, uid: u32) -> SessionUser {
    SessionUser { name: name.to_string(), uid, gid: uid, home: format!("/home/{name}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::process::Command;

    const PASSWD: &str = "root:x:0:0:root:/root:/bin/bash\n\
         geckouser:x:1000:1000:Gecko User:/home/geckouser:/bin/bash\n\
         pyxisapp:x:1001:1001::/home/pyxisapp:/usr/sbin/nologin\n\
         ada:x:1002:1002:Ada,,,:/home/ada:/bin/bash\n\
         grace:x:2000:2001::/srv/grace:/bin/bash\n\
         nohome:x:1500:1500:::/bin/bash\n\
         sysd:x:999:999::/var/lib/sysd:/usr/sbin/nologin\n\
         bot:x:10001:10001::/home/bot:/bin/bash\n\
         nobody:x:65534:65534:nobody:/nonexistent:/usr/sbin/nologin\n";

    fn resolved(passwd: &str, session_file: Option<&str>) -> SessionUser {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("etc")).unwrap();
        fs::create_dir_all(dir.path().join("var/lib/pyxis")).unwrap();
        fs::write(dir.path().join("etc/passwd"), passwd).unwrap();
        let file = dir.path().join("var/lib/pyxis/session-user");
        if let Some(text) = session_file {
            fs::write(&file, text).unwrap();
        }
        resolve(&Users::with_root(dir.path()), &file)
    }

    #[test]
    fn no_file_is_geckouser() {
        let u = resolved(PASSWD, None);
        assert_eq!(u, SessionUser::default_user());
        assert_eq!(u.runtime_dir(), "/run/user/1000");
        assert_eq!(u.host_socket(), "/run/user/1000/wayland-0");
        assert_eq!(u.owner(), "1000:1000");
    }

    #[test]
    fn a_named_user_is_resolved_from_passwd() {
        let u = resolved(PASSWD, Some("ada\n"));
        assert_eq!(u, SessionUser { name: "ada".into(), uid: 1002, gid: 1002, home: "/home/ada".into() });
        assert_eq!(u.runtime_dir(), "/run/user/1002");
        assert_eq!(u.echo_dir(), "/run/user/1002/pyxis");
        let g = resolved(PASSWD, Some("grace"));
        assert_eq!((g.uid, g.gid, g.home.as_str()), (2000, 2001, "/srv/grace"));
        // An empty home field reads as /home/<name>, as accounts.rs does.
        assert_eq!(resolved(PASSWD, Some("nohome")).home, "/home/nohome");
    }

    #[test]
    fn the_file_can_never_make_a_system_or_app_account_the_shell() {
        for bad in [
            "root", "pyxisapp", "sysd", "bot", "nobody", "nosuchuser", "", "  ", "../etc",
            "Ada", "ada:x", "ada extra",
        ] {
            let u = resolved(PASSWD, Some(bad));
            assert_eq!(u.name, "geckouser", "{bad:?}");
            assert_eq!(u.uid, 1000, "{bad:?}");
        }
        // Whitespace around a good name is fine; only the first line counts.
        assert_eq!(resolved(PASSWD, Some("  ada  \nroot\n")).name, "ada");
    }

    #[test]
    fn geckouser_takes_its_numbers_from_passwd_and_the_image_when_absent() {
        let moved = "geckouser:x:1100:1100::/home/geckouser:/bin/bash\n";
        let u = resolved(moved, None);
        assert_eq!((u.name.as_str(), u.uid), ("geckouser", 1100));
        // No passwd entry at all (a dev host): the image's constants.
        assert_eq!(resolved("root:x:0:0::/root:/bin/sh\n", None), SessionUser::default_user());
    }

    #[test]
    fn a_missing_passwd_still_answers() {
        let dir = tempfile::tempdir().unwrap();
        let u = resolve(&Users::with_root(dir.path()), &dir.path().join("session-user"));
        assert_eq!(u, SessionUser::default_user());
    }

    #[test]
    fn with_user_scopes_the_answer_to_the_closure() {
        assert_eq!(session_user().uid, 1000);
        with_user(test_user("ada", 1002), || {
            assert_eq!(session_user().name, "ada");
            with_user(test_user("bo", 1003), || assert_eq!(session_user().uid, 1003));
            assert_eq!(session_user().uid, 1002);
        });
        assert_eq!(session_user().uid, 1000);
    }

    /// The shell helper units use must give the Rust code's answers.
    #[test]
    fn the_shell_helper_agrees_with_the_rust_resolver() {
        let helper = Path::new(env!("CARGO_MANIFEST_DIR")).join("../system/libexec/session-user");
        assert!(helper.is_file(), "{}", helper.display());
        let cases: [Option<&str>; 14] = [
            None, Some("ada\n"), Some("grace"), Some("nohome"), Some("root"), Some("pyxisapp"),
            Some("sysd"), Some("bot"), Some("nobody"), Some("nosuchuser"), Some(""), Some("../etc"),
            Some("Ada"), Some("  ada  \nroot\n"),
        ];
        for case in cases {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir_all(dir.path().join("etc")).unwrap();
            fs::create_dir_all(dir.path().join("var/lib/pyxis")).unwrap();
            fs::write(dir.path().join("etc/passwd"), PASSWD).unwrap();
            let file = dir.path().join("var/lib/pyxis/session-user");
            if let Some(text) = case {
                fs::write(&file, text).unwrap();
            }
            let want = resolve(&Users::with_root(dir.path()), &file);
            let out = Command::new("sh")
                .arg(&helper)
                .arg("env")
                .env("PYXIS_ROOT", dir.path())
                .output()
                .unwrap();
            assert!(out.status.success(), "{case:?}: {}", String::from_utf8_lossy(&out.stderr));
            let text = String::from_utf8(out.stdout).unwrap();
            let field = |k: &str| {
                text.lines()
                    .find_map(|l| l.strip_prefix(&format!("{k}=")))
                    .unwrap_or_else(|| panic!("{case:?}: no {k} in {text}"))
                    .to_string()
            };
            assert_eq!(field("SESSION_NAME"), want.name, "{case:?}");
            assert_eq!(field("SESSION_UID"), want.uid.to_string(), "{case:?}");
            assert_eq!(field("SESSION_GID"), want.gid.to_string(), "{case:?}");
            assert_eq!(field("SESSION_HOME"), want.home, "{case:?}");
        }
    }

    /// For a non-default user the generator replaces every line the units
    /// name geckouser or 1000 on; for the default it writes nothing.
    #[test]
    fn the_generator_rewrites_the_session_units_for_another_user_only() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let helper = root.join("system/libexec/session-user");
        let generator = root.join("system/systemd/system-generators/pyxis-session-user");
        let run = |session_file: Option<&str>| {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir_all(dir.path().join("etc")).unwrap();
            fs::create_dir_all(dir.path().join("var/lib/pyxis")).unwrap();
            fs::write(dir.path().join("etc/passwd"), PASSWD).unwrap();
            if let Some(t) = session_file {
                fs::write(dir.path().join("var/lib/pyxis/session-user"), t).unwrap();
            }
            let out = dir.path().join("gen");
            let tmpfiles = dir.path().join("tmpfiles");
            let status = Command::new("sh")
                .arg(&generator)
                .arg(&out)
                .env("PYXIS_ROOT", dir.path())
                .env("PYXIS_SESSION_USER_HELPER", &helper)
                .env("PYXIS_TMPFILES_DIR", &tmpfiles)
                .status()
                .unwrap();
            assert!(status.success());
            (dir, out, tmpfiles)
        };

        let (_d, out, tmpfiles) = run(None);
        // Only what starts the default user's session (test_session_user_generator.py).
        let units = |out: &Path| fs::read_dir(out).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>();
        assert_eq!(units(&out), ["pyxis-shell.service.d"], "nothing else for the default user");
        assert!(!out.join("pyxis-shell.service.d/10-session-user.conf").exists());
        assert!(tmpfiles.exists());
        let (_d, out, _) = run(Some("nosuchuser"));
        assert_eq!(units(&out), ["pyxis-shell.service.d"], "an unusable name is the default user");

        let (_d, out, tmpfiles) = run(Some("ada"));
        let read = |p: &str| fs::read_to_string(out.join(p)).unwrap_or_else(|e| panic!("{p}: {e}"));
        let shell = read("pyxis-shell.service.d/10-session-user.conf");
        for want in [
            "User=ada",
            "Environment=PYXIS_SHELL_OWNER=1002:1002",
            "Environment=HOME=/home/ada",
            "WorkingDirectory=/home/ada",
            "After=pyxis-evo.service pyxis-echo.service user@1002.service",
            "user-runtime-dir@1002.service",
            "handover /run/user/1002/wayland-0 40 ada:1002 0600",
            "handover /run/user/1002/pulse/native 20",
        ] {
            assert!(shell.contains(want), "{want}\n{shell}");
        }
        let echo = read("pyxis-echo.service.d/10-session-user.conf");
        assert!(echo.contains("handover /run/user/1002/pyxis/echo.sock 20 ada:1002 0666 --parent"), "{echo}");
        assert!(echo.contains("Requires=user-runtime-dir@1002.service"), "{echo}");
        let evo = read("pyxis-evo.service.d/10-session-user.conf");
        assert!(evo.contains("user-runtime-dir@1002.service"), "{evo}");
        let env = read("pyxis-session-user.env");
        assert!(env.contains("PYXIS_RUNTIME_DIR=/run/user/1002") && env.contains("XDG_RUNTIME_DIR=/run/user/1002"));
        for unit in ["pyxis-echo", "pyxis-evo", "pyxis-shell", "pyxis-shift"] {
            assert!(read(&format!("{unit}.service.d/10-session-user.conf")).contains("EnvironmentFile="), "{unit}");
        }
        assert!(read("user-runtime-dir@1002.service.d/10-pyxis.conf").contains("chmod 0711 /run/user/1002"));
        let tf = fs::read_to_string(tmpfiles.join("pyxis-session-user.conf")).unwrap();
        for want in ["d  /run/user/1002 0711 ada 1002", "f  /var/lib/systemd/linger/ada", "d  /home/ada ", "F  /var/log/vela.log 0644 ada 1002"] {
            assert!(tf.contains(want), "{want}\n{tf}");
        }
        // Nothing in what it wrote still names the default user.
        for name in ["pyxis-shell", "pyxis-echo", "pyxis-evo"] {
            let text = read(&format!("{name}.service.d/10-session-user.conf"));
            assert!(!text.contains("geckouser") && !text.contains("1000"), "{name}\n{text}");
        }
    }
}
