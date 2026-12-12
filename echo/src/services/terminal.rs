//! Terminal service — a real PTY-backed interactive shell.
//!
//! Replaces Bloom's `TerminalApp.tsx`, which was a purely client-side
//! xterm.js instance running a hand-rolled fake command switch (`help`,
//! `ls` against a hardcoded `FAKE_FILESYSTEM`, etc.) with no real process
//! behind it at all. This service opens a genuine pseudo-terminal
//! (`nix::pty::openpty`), forks a real shell (`/bin/bash`) attached to the
//! slave side as its controlling terminal, and streams the master side's
//! output back over Echo as `TerminalOutput` signals, with keystrokes
//! written back in via `Write`. The shell now does everything a real shell
//! does — job control, `$PATH` resolution, pipes, real `ls`, tab
//! completion via bash's own line editing, etc. — because it *is* one.
//!
//! Kept in-process inside `echo` daemon, same convention as
//! [`crate::services::apphost::AppHost`]/[`crate::services::nova::Nova`].
//!
//! Known simplification (v1, not a correctness bug for typical shell use):
//! each PTY output chunk is converted with `String::from_utf8_lossy`
//! independently, so a multi-byte UTF-8 character split exactly across two
//! `read()`s could render as a replacement character. Buffering partial
//! multi-byte sequences across reads would fix this; not done here since
//! it's a rare cosmetic edge case (most PTY output is ASCII control
//! sequences + ASCII text) and shouldn't block landing a real terminal.

use anyhow::{anyhow, Context, Result};
use nix::unistd::setsid;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::io;
use std::ffi::CString;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, RwLock, Weak};
use std::time::Duration;
use uuid::Uuid;

use crate::services::accounts::{PasswdEntry, Users};
use crate::session_user::session_user;
use crate::services::session::current_session_user;
use crate::IPCBus;

pub const TERMINAL_IFACE: &str = "org.pyxis.terminal";

/// How often the ticker looks at every open session for a change `cwd` or
/// foreground job that no output announced (`cd` in a quiet shell, a job that
/// finishes without printing).
const STATUS_TICK: Duration = Duration::from_secs(1);

/// How often a reader that is waiting for output checks whether a closed
/// session's shell has died.
const CLOSE_POLL_MS: libc::c_int = 100;

/// Longest `job.command` sent, in characters.
const JOB_COMMAND_MAX: usize = 200;

/// The foreground job of a session: the pty's foreground process group when it
/// is not the shell's own.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Job {
    pid: u32,
    command: String,
}

/// What `TerminalStatus` carries. Compared against the last one sent so a
/// signal goes out only when something changed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Status {
    cwd: String,
    job: Option<Job>,
}

impl Status {
    fn to_json(&self, terminal_id: &str) -> Value {
        json!({
            "terminalId": terminal_id,
            "cwd": self.cwd,
            "job": self.job.as_ref().map(|j| json!({ "pid": j.pid, "command": j.command })),
        })
    }
}

struct TerminalSession {
    master: OwnedFd,
    child: Child,
    last_status: Option<Status>,
    /// `close()` has killed the shell. From then on the reader stops waiting
    /// for the pty to hang up: see `reap_if_closed`.
    closing: bool,
}

pub struct TerminalService {
    sessions: RwLock<HashMap<String, TerminalSession>>,
    bus: RwLock<Option<Arc<IPCBus>>>,
    runtime: RwLock<Option<tokio::runtime::Handle>>,
    /// Whether the status ticker thread is running; it exits when the last
    /// session closes and the next `open` starts it again.
    ticker_running: AtomicBool,
    /// Every signal emitted, so tests can read what the bus would have carried.
    #[cfg(test)]
    emitted: std::sync::Mutex<Vec<(&'static str, Value)>>,
}

impl TerminalService {
    fn new() -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
            bus: RwLock::new(None),
            runtime: RwLock::new(None),
            ticker_running: AtomicBool::new(false),
            #[cfg(test)]
            emitted: std::sync::Mutex::new(Vec::new()),
        }
    }

    pub fn global() -> &'static Arc<TerminalService> {
        static SERVICE: OnceLock<Arc<TerminalService>> = OnceLock::new();
        SERVICE.get_or_init(|| Arc::new(TerminalService::new()))
    }

    /// Wire the bus AND capture a tokio runtime handle — the PTY reader
    /// runs on a plain OS thread (blocking `read()`, not async), so it
    /// needs a `Handle` to hop back onto the async runtime to actually
    /// call `bus.emit_signal`, the same pattern evo's `echo_ipc.rs` uses
    /// for its own sync-context signal emission.
    pub fn set_bus(&self, bus: Arc<IPCBus>) {
        if let Ok(mut slot) = self.bus.write() {
            *slot = Some(bus);
        }
        if let Ok(mut slot) = self.runtime.write() {
            *slot = Some(tokio::runtime::Handle::current());
        }
    }

    fn bus_snapshot(&self) -> Option<Arc<IPCBus>> {
        self.bus.read().ok().and_then(|g| g.clone())
    }

    fn runtime_snapshot(&self) -> Option<tokio::runtime::Handle> {
        self.runtime.read().ok().and_then(|g| g.clone())
    }

    fn emit(&self, signal_name: &'static str, payload: Value) {
        #[cfg(test)]
        self.emitted.lock().unwrap().push((signal_name, payload.clone()));
        let (Some(bus), Some(handle)) = (self.bus_snapshot(), self.runtime_snapshot()) else {
            return;
        };
        handle.spawn(async move {
            if let Err(e) = bus.emit_signal(TERMINAL_IFACE, signal_name, payload).await {
                tracing::warn!("Terminal signal '{}' failed: {}", signal_name, e);
            }
        });
    }

    /// Open a new PTY-backed shell session. Returns the new `terminalId`.
    ///
    /// `cwd`, when given, is where the shell starts, if it is an absolute path
    /// to a directory the session user can enter; otherwise the shell starts
    /// where it always did (the user's home).
    pub fn open(self: &Arc<Self>, cols: u16, rows: u16, cwd: Option<&str>) -> Result<String> {
        let pty = open_pty(cols, rows)?;
        let slave_raw: RawFd = pty.slave.as_raw_fd();

        // Command needs three independent fds for stdin/stdout/stderr, all
        // referring to the same pty slave — dup the slave twice more so
        // each Stdio::from(OwnedFd) below owns a distinct descriptor
        // (Stdio consumes/closes its fd after dup2'ing it into the child).
        let stdin_fd = pty.slave;
        let stdout_fd = dup_owned(slave_raw)?;
        let stderr_fd = dup_owned(slave_raw)?;

        let running_as_root = unsafe { libc::geteuid() } == 0;
        let users = Users::system();
        let active_user = current_session_user();
        let plan = build_shell_launch_plan(running_as_root, &users, &active_user);

        if let Some(ref target) = plan.drop_to {
            // Grant slave TTY ownership to the non-root user before dropping credentials.
            let rc = unsafe {
                libc::fchown(
                    slave_raw,
                    target.uid as libc::uid_t,
                    target.gid as libc::gid_t,
                )
            };
            if rc != 0 {
                return Err(io::Error::last_os_error()).context("fchown pty slave");
            }
        }

        let mut cmd = Command::new(&plan.shell);
        cmd.arg("-i")
            .stdin(Stdio::from(stdin_fd))
            .stdout(Stdio::from(stdout_fd))
            .stderr(Stdio::from(stderr_fd));

        configure_session_env(&mut cmd, plan.drop_to.as_ref(), &plan.shell);

        let drop_ids = plan
            .drop_to
            .as_ref()
            .map(|t| (t.uid as libc::uid_t, t.gid as libc::gid_t));
        // Built here, used in the child: it can't allocate after the fork.
        let start_dir = cwd.and_then(start_dir_cstring);

        // SAFETY: setsid(), ioctl(TIOCSCTTY), setgroups(), setresgid(),
        // setresuid(), get*id(), and setuid() are all async-signal-safe and
        // only operate on this child process's credentials/session/fd state
        // between fork and exec without touching heap allocation or locks.
        unsafe {
            cmd.pre_exec(move || {
                setsid().map_err(|e| io::Error::from_raw_os_error(e as i32))?;
                if libc::ioctl(slave_raw, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                if let Some((uid, gid)) = drop_ids {
                    if libc::setgroups(0, std::ptr::null()) != 0 {
                        return Err(io::Error::last_os_error());
                    }
                    if libc::setresgid(gid, gid, gid) != 0 {
                        return Err(io::Error::last_os_error());
                    }
                    if libc::setresuid(uid, uid, uid) != 0 {
                        return Err(io::Error::last_os_error());
                    }
                    if libc::geteuid() != uid
                        || libc::getuid() != uid
                        || libc::getegid() != gid
                        || libc::getgid() != gid
                    {
                        return Err(io::Error::from_raw_os_error(libc::EPERM));
                    }
                    if libc::setuid(0) == 0 {
                        return Err(io::Error::from_raw_os_error(libc::EPERM));
                    }
                }
                // After the drop, so the kernel checks the path with the
                // session user's permissions, not root's. A failure leaves
                // the directory as it was (home): the fallback.
                if let Some(dir) = &start_dir {
                    libc::chdir(dir.as_ptr());
                }
                Ok(())
            });
        }

        // `Command::spawn()` dup2's each `Stdio::from(OwnedFd)` onto the
        // child's 0/1/2 post-fork and closes the *parent's* copy of that
        // exact fd automatically once spawn() returns — so all three
        // stdin_fd/stdout_fd/stderr_fd are already closed on our side here;
        // only the child's dup'd descriptors (kept alive across its exec)
        // still reference the pty slave.
        let child = cmd.spawn().context("spawn shell")?;

        let terminal_id = Uuid::new_v4().to_string();
        let master_raw = pty.master.as_raw_fd();

        {
            let mut sessions = self
                .sessions
                .write()
                .map_err(|_| anyhow!("sessions lock poisoned"))?;
            sessions.insert(
                terminal_id.clone(),
                TerminalSession {
                    master: pty.master,
                    child,
                    last_status: None,
                    closing: false,
                },
            );
        }

        self.spawn_reader(terminal_id.clone(), master_raw);
        self.ensure_ticker();
        self.emit("TerminalOpened", json!({ "terminalId": terminal_id }));
        self.check_status(&terminal_id);
        Ok(terminal_id)
    }

    /// Compare a session's `cwd` and foreground job with what was last sent
    /// and emit `TerminalStatus` if either changed. Cheap (a `readlink`, an
    /// `ioctl`, and a `/proc` read only while a job runs), so the reader calls
    /// it after every batch. Holding the write lock makes compare-and-emit
    /// atomic against the ticker, so one change is announced once.
    fn check_status(&self, terminal_id: &str) {
        let Ok(mut sessions) = self.sessions.write() else {
            return;
        };
        let Some(session) = sessions.get_mut(terminal_id) else {
            return;
        };
        let Some(status) = read_status(session) else {
            return;
        };
        if session.last_status.as_ref() != Some(&status) {
            self.emit("TerminalStatus", status.to_json(terminal_id));
            session.last_status = Some(status);
        }
    }

    /// Start the one thread that re-checks every open session each tick. It
    /// holds only a `Weak` and exits once no session is left.
    fn ensure_ticker(self: &Arc<Self>) {
        if self.ticker_running.swap(true, Ordering::AcqRel) {
            return;
        }
        let service = Arc::downgrade(self);
        std::thread::Builder::new()
            .name("pty-status-ticker".into())
            .spawn(move || ticker_loop(service))
            .expect("spawn pty status ticker thread");
    }

    fn spawn_reader(self: &Arc<Self>, terminal_id: String, master_raw: RawFd) {
        let service = self.clone();
        std::thread::Builder::new()
            .name(format!("pty-reader-{terminal_id}"))
            .spawn(move || {
                let mut buf = [0u8; 4096];
                let mut pending = Vec::<u8>::with_capacity(4100);
                loop {
                    // Wait for output, but not forever: a closed session's
                    // pty may never hang up (see `reap_if_closed`).
                    let mut pfd = libc::pollfd {
                        fd: master_raw,
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    // SAFETY: one valid pollfd; the fd stays open until this
                    // thread removes the session.
                    let ready = unsafe { libc::poll(&mut pfd, 1, CLOSE_POLL_MS) };
                    if ready == 0 {
                        if service.reap_if_closed(&terminal_id) {
                            break;
                        }
                        continue;
                    }
                    if ready < 0 {
                        if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                            continue;
                        }
                        break;
                    }
                    match nix::unistd::read(master_raw, &mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            pending.extend_from_slice(&buf[..n]);
                            let text = drain_utf8_prefix(&mut pending);
                            if !text.is_empty() {
                                service.emit(
                                    "TerminalOutput",
                                    json!({ "terminalId": terminal_id, "data": text }),
                                );
                            }
                            service.check_status(&terminal_id);
                        }
                        Err(_) => break,
                    }
                }
                if !pending.is_empty() {
                    let trailing = String::from_utf8_lossy(&pending).to_string();
                    service.emit(
                        "TerminalOutput",
                        json!({ "terminalId": terminal_id, "data": trailing }),
                    );
                }
                let session = service
                    .sessions
                    .write()
                    .ok()
                    .and_then(|mut sessions| sessions.remove(&terminal_id));
                // The pty closed, so the shell has exited or is about to.
                // Reap it here (nothing else waits on it) and report how it
                // ended: the signal is sent only after the wait.
                let exit_code = session
                    .and_then(|mut session| session.child.wait().ok())
                    .and_then(exit_code_of);
                service.emit(
                    "TerminalClosed",
                    json!({ "terminalId": terminal_id, "exitCode": exit_code }),
                );
            })
            .expect("spawn pty reader thread");
    }

    /// For a session `close()` has killed: whether its shell has died and been
    /// reaped. The pty hangs up (so the reader sees EOF) only once *every*
    /// holder of the slave is gone, and a descendant of the shell (a
    /// background job, a half-started rc script) can outlive it. Waiting for
    /// that would withhold `TerminalClosed` and the exit code for as long as
    /// the straggler lives, though both are already known. `Child::wait`
    /// afterwards returns the status `try_wait` cached.
    fn reap_if_closed(&self, terminal_id: &str) -> bool {
        let Ok(mut sessions) = self.sessions.write() else {
            return false;
        };
        let Some(session) = sessions.get_mut(terminal_id) else {
            return false;
        };
        session.closing && matches!(session.child.try_wait(), Ok(Some(_)))
    }

    /// Write keystrokes/input to the shell's stdin (the pty master).
    pub fn write(&self, terminal_id: &str, data: &str) -> Result<()> {
        let sessions = self
            .sessions
            .read()
            .map_err(|_| anyhow!("sessions lock poisoned"))?;
        let session = sessions
            .get(terminal_id)
            .ok_or_else(|| anyhow!("terminal '{}' not found", terminal_id))?;
        nix::unistd::write(session.master.as_raw_fd(), data.as_bytes())
            .context("write to pty master")?;
        Ok(())
    }

    /// Update the PTY's window size (so `$COLUMNS`/`$LINES`-aware programs,
    /// and the shell's own line-wrapping, match the actual xterm.js size).
    pub fn resize(&self, terminal_id: &str, cols: u16, rows: u16) -> Result<()> {
        let sessions = self
            .sessions
            .read()
            .map_err(|_| anyhow!("sessions lock poisoned"))?;
        let session = sessions
            .get(terminal_id)
            .ok_or_else(|| anyhow!("terminal '{}' not found", terminal_id))?;
        let winsize = libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let ret = unsafe {
            libc::ioctl(session.master.as_raw_fd(), libc::TIOCSWINSZ as _, &winsize)
        };
        if ret < 0 {
            return Err(io::Error::last_os_error()).context("ioctl TIOCSWINSZ");
        }
        Ok(())
    }

    /// Terminate the shell and clean up. The reader thread notices the shell
    /// is gone (the master hanging up, or `reap_if_closed`) and removes the
    /// session/emits `TerminalClosed` itself, so this only needs to signal the
    /// child.
    pub fn close(&self, terminal_id: &str) -> Result<()> {
        let mut sessions = self
            .sessions
            .write()
            .map_err(|_| anyhow!("sessions lock poisoned"))?;
        let session = sessions
            .get_mut(terminal_id)
            .ok_or_else(|| anyhow!("terminal '{}' not found", terminal_id))?;
        let _ = session.child.kill();
        session.closing = true;
        Ok(())
    }
}

/// A shell's exit code as shells report it: its own code, or `128 + signal`
/// when a signal killed it.
fn exit_code_of(status: ExitStatus) -> Option<i32> {
    status.code().or_else(|| status.signal().map(|sig| 128 + sig))
}

fn ticker_loop(service: Weak<TerminalService>) {
    loop {
        std::thread::sleep(STATUS_TICK);
        let Some(service) = service.upgrade() else {
            return;
        };
        let ids: Vec<String> = match service.sessions.read() {
            Ok(sessions) => sessions.keys().cloned().collect(),
            Err(_) => return,
        };
        if ids.is_empty() {
            // Say we're stopping, then look once more: an `open` that landed
            // in between saw the flag set and started nothing.
            service.ticker_running.store(false, Ordering::Release);
            let empty = service.sessions.read().map(|s| s.is_empty()).unwrap_or(true);
            if empty || service.ticker_running.swap(true, Ordering::AcqRel) {
                return;
            }
            continue;
        }
        for id in ids {
            service.check_status(&id);
        }
    }
}

/// Read a session's current status: `cwd` from `/proc/<shell>/cwd`, and the
/// foreground process group of the pty. `None` when the cwd can't be read (the
/// shell is gone), so a dying session sends nothing odd.
fn read_status(session: &TerminalSession) -> Option<Status> {
    let shell_pid = session.child.id();
    let cwd = fs::read_link(format!("/proc/{shell_pid}/cwd")).ok()?;
    // SAFETY: tcgetpgrp only reads from an fd this session owns.
    let fg = unsafe { libc::tcgetpgrp(session.master.as_raw_fd()) };
    let job = (fg > 0 && fg as u32 != shell_pid).then(|| Job {
        pid: fg as u32,
        command: job_command(fg as u32),
    });
    Some(Status {
        cwd: cwd.to_string_lossy().into_owned(),
        job,
    })
}

/// `/proc/<pid>/cmdline` with its NULs as spaces, capped at
/// [`JOB_COMMAND_MAX`] characters. A process mid-`exec` (or a kernel thread)
/// has an empty cmdline, so `comm` stands in; empty if the process is gone.
fn job_command(pid: u32) -> String {
    let cmdline = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    let text = String::from_utf8_lossy(&cmdline);
    let joined = text.trim_end_matches('\0').replace('\0', " ");
    let joined = if joined.is_empty() {
        fs::read_to_string(format!("/proc/{pid}/comm"))
            .map(|c| c.trim_end().to_string())
            .unwrap_or_default()
    } else {
        joined
    };
    joined.chars().take(JOB_COMMAND_MAX).collect()
}

/// The directory a caller asked the shell to start in, as a C string, if it is
/// worth trying: absolute, no NUL. Whether it exists and is enterable is
/// decided by `chdir` in the child, as the session user.
fn start_dir_cstring(dir: &str) -> Option<CString> {
    if !dir.starts_with('/') {
        return None;
    }
    CString::new(Path::new(dir).as_os_str().as_bytes()).ok()
}

struct ShellLaunchPlan {
    shell: String,
    drop_to: Option<PasswdEntry>,
}

/// The session user, from the install's own numbers: what a terminal drops
/// to when the active user can't be resolved.
fn default_unprivileged_user() -> PasswdEntry {
    let shell = session_user();
    PasswdEntry {
        name: shell.name,
        uid: shell.uid,
        gid: shell.gid,
        full_name: String::new(),
        home: shell.home,
    }
}

/// Resolve the non-root session user account whose interactive shell should
/// run under the terminal PTY when `echo-daemon` runs as `root`.
fn resolve_terminal_user(users: &Users, active_user: &str) -> PasswdEntry {
    let candidate = users
        .require_real(active_user)
        .ok()
        .or_else(|| users.require_real(&session_user().name).ok())
        .or_else(|| users.real_users().ok().and_then(|mut all| all.drain(..).next()))
        .unwrap_or_else(default_unprivileged_user);
    if candidate.uid == 0 || candidate.gid == 0 {
        default_unprivileged_user()
    } else {
        candidate
    }
}

fn resolve_user_shell(users: &Users, username: &str) -> String {
    if let Ok(text) = fs::read_to_string(users.passwd_path()) {
        if let Some(shell) = text.lines().find_map(|line| {
            let mut fields = line.split(':');
            if fields.next() != Some(username) {
                return None;
            }
            fields
                .nth(5)
                .map(str::trim)
                .filter(|s| {
                    s.starts_with('/')
                        && !s.ends_with("/nologin")
                        && !s.ends_with("/false")
                        && Path::new(s).is_file()
                })
                .map(str::to_string)
        }) {
            return shell;
        }
    }
    if Path::new("/bin/bash").is_file() {
        "/bin/bash".to_string()
    } else {
        std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string())
    }
}

fn build_shell_launch_plan(
    running_as_root: bool,
    users: &Users,
    session_user: &str,
) -> ShellLaunchPlan {
    if !running_as_root {
        return ShellLaunchPlan {
            shell: std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".to_string()),
            drop_to: None,
        };
    }
    let target = resolve_terminal_user(users, session_user);
    let shell = resolve_user_shell(users, &target.name);
    ShellLaunchPlan {
        shell,
        drop_to: Some(target),
    }
}

/// PATH for every interactive shell the daemon opens.
const SESSION_PATH: &str = "/usr/local/bin:/usr/bin:/bin";

/// Build the shell's environment from nothing: the daemon's own (root's, under
/// systemd) is never inherited. Only what a shell needs is set.
///
/// With a drop (the root daemon, the normal case), `configure_unprivileged_env`
/// supplies HOME, USER, LOGNAME, SHELL and XDG_RUNTIME_DIR for the target user.
/// Without one (a daemon run as an ordinary user), the same variables are
/// carried over from the daemon, since that user is the session's user.
fn configure_session_env(cmd: &mut Command, target: Option<&PasswdEntry>, shell: &str) {
    cmd.env_clear()
        .env("TERM", "xterm-256color")
        .env("PATH", SESSION_PATH);
    if let Some(lang) = std::env::var_os("LANG") {
        cmd.env("LANG", lang);
    }
    match target {
        Some(target) => configure_unprivileged_env(cmd, target, shell),
        None => {
            cmd.env("SHELL", shell)
                .env("HOME", std::env::var_os("HOME").unwrap_or_else(|| "/".into()));
            for key in ["USER", "LOGNAME", "XDG_RUNTIME_DIR"] {
                if let Some(value) = std::env::var_os(key) {
                    cmd.env(key, value);
                }
            }
        }
    }
}

fn configure_unprivileged_env(cmd: &mut Command, target: &PasswdEntry, shell: &str) {
    cmd.env("HOME", &target.home)
        .env("USER", &target.name)
        .env("LOGNAME", &target.name)
        .env("SHELL", shell);
    let target_runtime_dir = format!("/run/user/{}", target.uid);
    if Path::new(&target_runtime_dir).is_dir() {
        cmd.env("XDG_RUNTIME_DIR", target_runtime_dir);
    } else {
        cmd.env_remove("XDG_RUNTIME_DIR");
    }
    if Path::new(&target.home).is_dir() {
        cmd.current_dir(&target.home);
    }
}

fn dup_owned(fd: RawFd) -> Result<OwnedFd> {
    // Plain libc (already a workspace dep) rather than pulling in nix's
    // separate "fs" feature just for this one call. Close-on-exec, like
    // the original: see `open_pty`.
    let dup = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0) };
    if dup < 0 {
        return Err(io::Error::last_os_error()).context("dup pty slave fd");
    }
    Ok(unsafe { OwnedFd::from_raw_fd(dup) })
}

struct Pty {
    master: OwnedFd,
    slave: OwnedFd,
}

/// A pty pair, both ends close-on-exec from the instant they exist.
///
/// `openpty(3)` hands back plain fds. Any other thread that forks and execs
/// before they are flagged (another `open`, or anything else in the daemon
/// that spawns a child) gives its child a copy, and a leaked *slave* keeps the
/// master from ever reading EOF when this terminal's own shell dies: no
/// `TerminalClosed`, no exit code, until the stranger exits too. So the pair
/// is made with `O_CLOEXEC` rather than flagged afterwards. `Command::spawn`
/// `dup2`s the slave onto the shell's 0/1/2, which clears the flag on those.
fn open_pty(cols: u16, rows: u16) -> Result<Pty> {
    let raw = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC) };
    if raw < 0 {
        return Err(io::Error::last_os_error()).context("posix_openpt");
    }
    // SAFETY: `raw` is a fresh fd nothing else owns.
    let master = unsafe { OwnedFd::from_raw_fd(raw) };
    if unsafe { libc::grantpt(raw) } != 0 {
        return Err(io::Error::last_os_error()).context("grantpt");
    }
    if unsafe { libc::unlockpt(raw) } != 0 {
        return Err(io::Error::last_os_error()).context("unlockpt");
    }
    let mut name = [0 as libc::c_char; 128];
    let rc = unsafe { libc::ptsname_r(raw, name.as_mut_ptr(), name.len()) };
    if rc != 0 {
        return Err(io::Error::from_raw_os_error(rc)).context("ptsname_r");
    }
    let slave_raw = unsafe {
        libc::open(
            name.as_ptr(),
            libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC,
        )
    };
    if slave_raw < 0 {
        return Err(io::Error::last_os_error()).context("open pty slave");
    }
    // SAFETY: as above.
    let slave = unsafe { OwnedFd::from_raw_fd(slave_raw) };
    let winsize = libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    if unsafe { libc::ioctl(raw, libc::TIOCSWINSZ as _, &winsize) } < 0 {
        return Err(io::Error::last_os_error()).context("ioctl TIOCSWINSZ");
    }
    Ok(Pty { master, slave })
}

/// Drain decodable UTF-8 from `pending`, retaining at most 3 trailing bytes
/// when the buffer ends mid-codepoint so the next `read()` completes it.
fn drain_utf8_prefix(pending: &mut Vec<u8>) -> String {
    let mut out = String::new();
    loop {
        match std::str::from_utf8(pending) {
            Ok(valid) => {
                out.push_str(valid);
                pending.clear();
                break;
            }
            Err(err) => {
                let valid_up_to = err.valid_up_to();
                if valid_up_to > 0 {
                    // SAFETY: `from_utf8` verified `..valid_up_to` is valid UTF-8.
                    let valid = unsafe { std::str::from_utf8_unchecked(&pending[..valid_up_to]) };
                    out.push_str(valid);
                    pending.drain(..valid_up_to);
                }
                match err.error_len() {
                    None => {
                        // Incomplete multi-byte sequence at the end of the buffer;
                        // retain the trailing bytes (1..=3) for the next read().
                        break;
                    }
                    Some(invalid_len) => {
                        out.push('\u{FFFD}');
                        pending.drain(..invalid_len);
                    }
                }
            }
        }
    }
    out
}

// ---------- JSON helpers consumed by the daemon dispatcher ----------

impl TerminalService {
    pub fn open_json(self: &Arc<Self>, cols: u16, rows: u16, cwd: Option<&str>) -> Result<Value> {
        let id = self.open(cols, rows, cwd)?;
        Ok(json!({ "terminalId": id }))
    }

    pub fn write_json(&self, terminal_id: &str, data: &str) -> Result<Value> {
        self.write(terminal_id, data)?;
        Ok(json!({ "success": true }))
    }

    pub fn resize_json(&self, terminal_id: &str, cols: u16, rows: u16) -> Result<Value> {
        self.resize(terminal_id, cols, rows)?;
        Ok(json!({ "success": true }))
    }

    pub fn close_json(&self, terminal_id: &str) -> Result<Value> {
        self.close(terminal_id)?;
        Ok(json!({ "success": true }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercises the real syscall path end to end (openpty, setsid +
    /// TIOCSCTTY in `pre_exec`, spawning an actual shell, writing to its
    /// stdin, resizing, killing it) with no bus wired up — `emit()` no-ops
    /// safely without one, so this validates the PTY mechanics themselves
    /// without needing a live Echo signal subscriber. A real regression
    /// here (wrong ioctl request constant, wrong pre_exec ordering causing
    /// the child to hang instead of exiting, etc.) would fail this test
    /// with a real `Err` surfaced through `?`, not a guess.
    #[tokio::test]
    async fn opens_writes_resizes_and_closes_a_real_shell() {
        let service = Arc::new(TerminalService::new());
        let id = { quiet_home(); service.open(80, 24, None).expect("open real pty + shell") };
        assert!(!id.is_empty());

        // Give the shell a moment to actually start before writing to it.
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        service
            .write(&id, "echo PTYMARKER_OK\n")
            .expect("write to real pty master");
        service.resize(&id, 100, 30).expect("resize real pty");

        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        service.close(&id).expect("close real session");
    }

    fn closed_code(service: &TerminalService, id: &str) -> Option<Value> {
        wait_for(|| {
            service.emitted.lock().unwrap().iter().find_map(|(name, p)| {
                (*name == "TerminalClosed" && p["terminalId"] == id).then(|| p["exitCode"].clone())
            })
        })
    }

    /// Poll `f` until it returns `Some`, for up to 10 s.
    fn wait_for<T>(mut f: impl FnMut() -> Option<T>) -> Option<T> {
        for _ in 0..200 {
            if let Some(v) = f() {
                return Some(v);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    /// The last `TerminalStatus` payload for `id`, if any.
    fn last_status(service: &TerminalService, id: &str) -> Option<Value> {
        service
            .emitted
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(name, p)| *name == "TerminalStatus" && p["terminalId"] == id)
            .map(|(_, p)| p.clone())
    }

    fn status_count(service: &TerminalService, id: &str) -> usize {
        service
            .emitted
            .lock()
            .unwrap()
            .iter()
            .filter(|(name, p)| *name == "TerminalStatus" && p["terminalId"] == id)
            .count()
    }

    /// Points `HOME` at an empty directory, once, so the test shells start
    /// without the developer's `~/.bashrc`. That file can run anything (pyenv's
    /// `rehash` takes a lock all concurrent shells queue on), and under load a
    /// shell then needs longer than the tests wait just to reach its prompt.
    fn quiet_home() {
        static HOME: OnceLock<tempfile::TempDir> = OnceLock::new();
        HOME.get_or_init(|| {
            let dir = tempfile::TempDir::new().unwrap();
            // SAFETY: first call, before any shell is spawned: every test
            // goes through `open_shell`, and `get_or_init` blocks the rest
            // until this has run.
            unsafe { std::env::set_var("HOME", dir.path()) };
            dir
        });
    }

    fn open_shell(service: &Arc<TerminalService>) -> String {
        quiet_home();
        service.open(80, 24, None).unwrap()
    }

    /// Every fd of `pid` that is a pty end, as (fd number, link target).
    fn pty_fds(pid: u32) -> Vec<(u32, String)> {
        let mut out = Vec::new();
        for entry in fs::read_dir(format!("/proc/{pid}/fd")).unwrap().flatten() {
            let Ok(target) = fs::read_link(entry.path()) else { continue };
            let target = target.to_string_lossy().into_owned();
            if target.starts_with("/dev/pts/") || target == "/dev/ptmx" {
                out.push((entry.file_name().to_string_lossy().parse().unwrap(), target));
            }
        }
        out
    }

    /// A shell must not inherit another terminal's pty (the root cause of the
    /// flaky `closed_*` tests: a slave leaked by a concurrent `open` kept the
    /// master from reading EOF). Opened one after the other this is
    /// deterministic for the master; the slave leaks only while a concurrent
    /// fork lands inside `open`, which `open_pty`'s O_CLOEXEC rules out.
    #[test]
    fn a_shell_inherits_no_other_terminals_pty() {
        let service = Arc::new(TerminalService::new());
        let first = open_shell(&service);
        let second = open_shell(&service);
        let pid = service.sessions.read().unwrap()[&second].child.id();
        // Give the shell time to exec (spawn() returns after the exec, but
        // bash may still be opening /dev/tty).
        std::thread::sleep(Duration::from_millis(200));
        let fds = pty_fds(pid);
        assert!(
            fds.iter().all(|(n, t)| t != "/dev/ptmx" && (*n <= 2 || *n == 255)),
            "shell holds extra pty fds: {fds:?}"
        );
        service.close(&first).unwrap();
        service.close(&second).unwrap();
    }

    #[test]
    fn closed_carries_the_exit_code_of_a_normal_exit() {
        let service = Arc::new(TerminalService::new());
        let id = open_shell(&service);
        service.write(&id, "exit 0\n").unwrap();
        assert_eq!(closed_code(&service, &id), Some(json!(0)));
    }

    #[test]
    fn closed_carries_a_nonzero_exit_code() {
        let service = Arc::new(TerminalService::new());
        let id = open_shell(&service);
        service.write(&id, "exit 42\n").unwrap();
        assert_eq!(closed_code(&service, &id), Some(json!(42)));
    }

    #[test]
    fn closed_reports_128_plus_signal_for_a_killed_shell() {
        let service = Arc::new(TerminalService::new());
        let id = open_shell(&service);
        service.close(&id).unwrap();
        assert_eq!(closed_code(&service, &id), Some(json!(128 + libc::SIGKILL)));
    }

    /// A descendant that outlives the shell keeps the pty slave open, so the
    /// master never hangs up. The closed event must not wait for it.
    #[test]
    fn closed_does_not_wait_for_a_background_job_holding_the_pty() {
        let service = Arc::new(TerminalService::new());
        let id = open_shell(&service);
        service.write(&id, "sleep 60 &\n").unwrap();
        let shell = service.sessions.read().unwrap()[&id].child.id();
        // The job has forked once the shell has a child of its own.
        wait_for(|| {
            fs::read_to_string(format!("/proc/{shell}/task/{shell}/children"))
                .ok()
                .filter(|c| !c.trim().is_empty())
        })
        .expect("background job started");
        service.close(&id).unwrap();
        assert_eq!(closed_code(&service, &id), Some(json!(128 + libc::SIGKILL)));
    }

    #[test]
    fn closed_is_emitted_after_the_output_and_the_reap() {
        let service = Arc::new(TerminalService::new());
        let id = open_shell(&service);
        service.write(&id, "echo bye; exit 3\n").unwrap();
        closed_code(&service, &id).expect("closed");
        let emitted = service.emitted.lock().unwrap();
        let closed_at = emitted.iter().position(|(n, _)| *n == "TerminalClosed").unwrap();
        assert!(emitted[closed_at + 1..].iter().all(|(n, _)| *n != "TerminalOutput"));
        assert!(service.sessions.read().unwrap().is_empty());
    }

    #[test]
    fn status_is_sent_once_after_open_and_not_repeated() {
        let service = Arc::new(TerminalService::new());
        let id = open_shell(&service);
        let first = last_status(&service, &id).expect("status right after open");
        assert!(first["cwd"].as_str().unwrap().starts_with('/'));
        assert!(first["job"].is_null());
        for _ in 0..5 {
            service.check_status(&id);
        }
        assert_eq!(status_count(&service, &id), 1);
        service.close(&id).unwrap();
    }

    #[test]
    fn status_reports_a_cd_and_a_foreground_sleep() {
        let dir = tempfile::TempDir::new().unwrap();
        let target = dir.path().canonicalize().unwrap();
        let service = Arc::new(TerminalService::new());
        let id = open_shell(&service);

        service.write(&id, &format!("cd '{}'\n", target.display())).unwrap();
        let want = target.to_string_lossy().into_owned();
        wait_for(|| {
            service.check_status(&id);
            last_status(&service, &id).filter(|s| s["cwd"] == want.as_str())
        })
        .expect("status after cd");

        service.write(&id, "sleep 30\n").unwrap();
        let status = wait_for(|| {
            service.check_status(&id);
            last_status(&service, &id).filter(|s| !s["job"].is_null())
        })
        .expect("status with a foreground job");
        assert_eq!(status["job"]["command"], "sleep 30");
        assert!(status["job"]["pid"].as_u64().unwrap() > 0);
        assert_eq!(status["cwd"], want.as_str());

        // Ctrl-C ends the sleep; the job goes back to null.
        service.write(&id, "\x03").unwrap();
        wait_for(|| {
            service.check_status(&id);
            last_status(&service, &id).filter(|s| s["job"].is_null())
        })
        .expect("status once the job ends");
        service.close(&id).unwrap();
    }

    #[test]
    fn job_command_is_joined_with_spaces_and_capped() {
        let mut child = Command::new("sleep").args(["30", "31"]).spawn().unwrap();
        // The cmdline of a process still inside exec is empty for a moment.
        let id = child.id();
        let command = wait_for(|| Some(job_command(id)).filter(|c| c.contains("30")));
        assert_eq!(command.as_deref(), Some("sleep 30 31"));
        child.kill().unwrap();
        child.wait().unwrap();

        let long = format!("sleep 30 # {}", "x".repeat(500));
        let mut child = Command::new("sh").arg("-c").arg(&long).spawn().unwrap();
        let id = child.id();
        let command = wait_for(|| Some(job_command(id)).filter(|c| c.contains("30")));
        assert_eq!(command.unwrap().chars().count(), JOB_COMMAND_MAX);
        child.kill().unwrap();
        child.wait().unwrap();

        assert_eq!(job_command(u32::MAX), "");
    }

    #[test]
    fn open_starts_in_a_valid_cwd() {
        let dir = tempfile::TempDir::new().unwrap();
        let target = dir.path().canonicalize().unwrap();
        let service = Arc::new(TerminalService::new());
        quiet_home();
        let id = service.open(80, 24, Some(target.to_str().unwrap())).unwrap();
        let status = last_status(&service, &id).unwrap();
        assert_eq!(status["cwd"], target.to_str().unwrap());
        service.close(&id).unwrap();
    }

    #[test]
    fn open_ignores_an_invalid_cwd() {
        let dir = tempfile::TempDir::new().unwrap();
        let file = dir.path().join("a-file");
        fs::write(&file, "").unwrap();
        let service = Arc::new(TerminalService::new());
        let baseline = {
            let id = open_shell(&service);
            let cwd = last_status(&service, &id).unwrap()["cwd"].clone();
            service.close(&id).unwrap();
            cwd
        };
        for bad in [
            dir.path().join("missing").to_str().unwrap().to_string(),
            file.to_str().unwrap().to_string(),
            "relative/dir".to_string(),
            "/tmp\0/x".to_string(),
        ] {
            quiet_home();
            let id = service.open(80, 24, Some(&bad)).unwrap();
            assert_eq!(last_status(&service, &id).unwrap()["cwd"], baseline, "{bad:?}");
            service.close(&id).unwrap();
        }
    }

    #[test]
    fn open_ignores_a_cwd_the_user_cannot_enter() {
        if unsafe { libc::geteuid() } == 0 {
            return; // root enters anything; the root path is checked after the drop
        }
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::TempDir::new().unwrap();
        let locked = dir.path().join("locked");
        fs::create_dir(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let service = Arc::new(TerminalService::new());
        quiet_home();
        let id = service.open(80, 24, Some(locked.to_str().unwrap())).unwrap();
        assert_ne!(last_status(&service, &id).unwrap()["cwd"], locked.to_str().unwrap());
        service.close(&id).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn reassembles_multibyte_utf8_split_across_reads() {
        let mut pending = Vec::new();
        // Split 3-byte box-drawing char "─" ([0xE2, 0x94, 0x80]) and 4-byte "🦎" ([0xF0, 0x9F, 0xA6, 0x8E]).
        pending.extend_from_slice(b"hi\xE2\x94");
        assert_eq!(drain_utf8_prefix(&mut pending), "hi");
        assert_eq!(pending, vec![0xE2, 0x94]);

        pending.extend_from_slice(b"\x80\xF0\x9F");
        assert_eq!(drain_utf8_prefix(&mut pending), "─");
        assert_eq!(pending, vec![0xF0, 0x9F]);

        pending.extend_from_slice(b"\xA6\x8E!");
        assert_eq!(drain_utf8_prefix(&mut pending), "🦎!");
        assert!(pending.is_empty());

        // Genuinely invalid byte between valid ASCII emits U+FFFD without dropping later data.
        pending.extend_from_slice(b"a\xFFb");
        assert_eq!(drain_utf8_prefix(&mut pending), "a\u{FFFD}b");
        assert!(pending.is_empty());
    }

    #[test]
    fn root_launch_plan_drops_to_active_non_root_user_with_shell_env() {
        let dir = tempfile::TempDir::new().unwrap();
        let home_alice = dir.path().join("home/alice");
        fs::create_dir_all(&home_alice).unwrap();
        fs::create_dir_all(dir.path().join("etc")).unwrap();
        fs::write(
            dir.path().join("etc/passwd"),
            format!(
                "root:x:0:0:root:/root:/bin/bash\n\
                 geckouser:x:1000:1000:Gecko:/home/geckouser:/bin/bash\n\
                 pyxisapp:x:1001:1001:Apps:/home/pyxisapp:/usr/sbin/nologin\n\
                 alice:x:1002:1002:Alice:{}:/bin/sh\n",
                home_alice.display()
            ),
        )
        .unwrap();

        let users = Users::with_root(dir.path());

        // Active secondary user is selected when present.
        let plan_alice = build_shell_launch_plan(true, &users, "alice");
        let drop_alice = plan_alice.drop_to.expect("root must drop privileges");
        assert_eq!(drop_alice.name, "alice");
        assert_eq!(drop_alice.uid, 1002);
        assert_eq!(drop_alice.gid, 1002);
        assert_eq!(drop_alice.home, home_alice.to_string_lossy());
        assert_eq!(plan_alice.shell, "/bin/sh");

        // Unknown/root session user falls back safely to geckouser (uid 1000), never root/pyxisapp.
        let plan_fallback = build_shell_launch_plan(true, &users, "root");
        let drop_fallback = plan_fallback.drop_to.expect("root fallback must drop privileges");
        assert_eq!(drop_fallback.name, "geckouser");
        assert_eq!(drop_fallback.uid, 1000);
        assert_eq!(drop_fallback.gid, 1000);
        assert_eq!(drop_fallback.home, "/home/geckouser");

        // With another session user the fallback is *that* user, never the
        // image's geckouser.
        crate::session_user::with_user(crate::session_user::test_user("ada", 1002), || {
            let both = tempfile::TempDir::new().unwrap();
            fs::create_dir_all(both.path().join("etc")).unwrap();
            fs::write(
                both.path().join("etc/passwd"),
                "root:x:0:0:root:/root:/bin/bash\n\
                 geckouser:x:1000:1000:Gecko:/home/geckouser:/bin/bash\n\
                 ada:x:1002:1002:Ada:/home/ada:/bin/sh\n",
            )
            .unwrap();
            let plan = build_shell_launch_plan(true, &Users::with_root(both.path()), "root");
            let drop = plan.drop_to.expect("root fallback must drop privileges");
            assert_eq!((drop.name.as_str(), drop.uid), ("ada", 1002));
            // No passwd at all: the session user's own numbers.
            let bare = Users::with_root(dir.path().join("no-passwd"));
            let drop = build_shell_launch_plan(true, &bare, "root").drop_to.unwrap();
            assert_eq!((drop.name.as_str(), drop.uid, drop.gid), ("ada", 1002, 1002));
            assert_eq!(drop.home, "/home/ada");
        });

        // Verify env propagation on the constructed Command.
        let mut cmd = Command::new(&plan_alice.shell);
        configure_session_env(&mut cmd, Some(&drop_alice), &plan_alice.shell);
        let envs: HashMap<_, _> = cmd
            .get_envs()
            .filter_map(|(k, v)| Some((k.to_str()?.to_string(), v?.to_str()?.to_string())))
            .collect();
        assert_eq!(envs.get("USER").map(String::as_str), Some("alice"));
        assert_eq!(envs.get("LOGNAME").map(String::as_str), Some("alice"));
        assert_eq!(envs.get("HOME").map(String::as_str), Some(drop_alice.home.as_str()));
        assert_eq!(envs.get("SHELL").map(String::as_str), Some("/bin/sh"));

        // Non-root daemon test mode leaves drop_to = None cleanly.
        let plan_non_root = build_shell_launch_plan(false, &users, "alice");
        assert!(plan_non_root.drop_to.is_none());
    }

    #[test]
    fn session_env_drops_inherited_variables() {
        // A variable set on the Command before the env is built stands in for
        // one the daemon might carry; it must not reach the shell.
        let mut cmd = Command::new("/bin/sh");
        cmd.env("ECHO_LEAK_CANARY", "root-secret");
        configure_session_env(&mut cmd, None, "/bin/sh");
        let envs: HashMap<String, Option<String>> = cmd
            .get_envs()
            .map(|(k, v)| {
                (k.to_string_lossy().into_owned(), v.map(|v| v.to_string_lossy().into_owned()))
            })
            .collect();
        assert!(!envs.contains_key("ECHO_LEAK_CANARY"));
        assert_eq!(envs.get("PATH").cloned().flatten().as_deref(), Some(SESSION_PATH));
        assert_eq!(envs.get("TERM").cloned().flatten().as_deref(), Some("xterm-256color"));
        assert_eq!(envs.get("SHELL").cloned().flatten().as_deref(), Some("/bin/sh"));
        assert!(envs.get("HOME").cloned().flatten().is_some());
    }

    #[test]
    fn session_env_for_a_dropped_user_is_built_from_nothing_too() {
        let dir = tempfile::TempDir::new().unwrap();
        let home = dir.path().join("home/bob");
        fs::create_dir_all(&home).unwrap();
        let target = PasswdEntry {
            name: "bob".into(),
            uid: 1234,
            gid: 1234,
            full_name: String::new(),
            home: home.to_string_lossy().into_owned(),
        };
        let mut cmd = Command::new("/bin/sh");
        cmd.env("ECHO_LEAK_CANARY", "root-secret");
        configure_session_env(&mut cmd, Some(&target), "/bin/sh");
        let envs: HashMap<String, Option<String>> = cmd
            .get_envs()
            .map(|(k, v)| {
                (k.to_string_lossy().into_owned(), v.map(|v| v.to_string_lossy().into_owned()))
            })
            .collect();
        assert!(!envs.contains_key("ECHO_LEAK_CANARY"));
        assert_eq!(envs.get("HOME").cloned().flatten().as_deref(), Some(target.home.as_str()));
        assert_eq!(envs.get("USER").cloned().flatten().as_deref(), Some("bob"));
        assert_eq!(envs.get("PATH").cloned().flatten().as_deref(), Some(SESSION_PATH));
    }
}
