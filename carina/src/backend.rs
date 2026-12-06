//! Everything Pyxis Recovery can do to the machine, behind one trait.
//!
//! The state machine (`machine.rs`) never touches a disk: it asks a `Backend`.
//! `RealBackend` (`real.rs`) runs `bootctl`, `e2fsck`, `journalctl` and the
//! rest; `FakeBackend` (`fake.rs`) records calls and answers from a script, so
//! every menu path, refusals included, is unit-tested on a laptop.
//!
//! Contract: docs/internal/pyxis-install-update-recovery-plan.md §1 and §6.

use std::fmt;

/// A progress report from a long action (fsck, copying, writing an image).
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub text: String,
    /// 0.0..=1.0 when known.
    pub fraction: Option<f32>,
}

impl Progress {
    pub fn new(text: impl Into<String>, fraction: Option<f32>) -> Self {
        Progress { text: text.into(), fraction }
    }
}

/// Where a backend reports progress. A plain closure so callers need no trait.
pub type Report<'a> = &'a mut dyn FnMut(Progress);

/// Why an action did not happen. `Refused` is a rule saying no (the user can
/// fix it); `Failed` is the machine saying no (a command failed, a disk is
/// missing). The menu words them differently.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    Refused(String),
    Failed(String),
}

impl Error {
    pub fn refused(msg: impl Into<String>) -> Self {
        Error::Refused(msg.into())
    }
    pub fn failed(msg: impl Into<String>) -> Self {
        Error::Failed(msg.into())
    }
    pub fn message(&self) -> &str {
        match self {
            Error::Refused(m) | Error::Failed(m) => m,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// One installed copy of Pyxis: a root partition and its UKI on the ESP.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub version: String,
    /// The boot entry id `bootctl set-oneshot` takes: the UKI's file name
    /// *without* its boot counter (`pyxis_<ver>.efi`), as systemd-boot names
    /// the entry. With the counter it names no entry and the one-shot is
    /// ignored (seen on a device: the default slot booted instead).
    pub entry_id: String,
    /// The UKI's file name on the ESP, boot counter included
    /// (`pyxis_<ver>+2-1.efi`).
    pub file: String,
    /// Boot tries left; `None` once the entry was blessed (no counter).
    pub tries_left: Option<u32>,
    /// systemd-boot skips an entry with no tries left: the health check
    /// never passed, which is why the user is here.
    pub bad: bool,
    /// systemd-boot's first choice: where a normal boot goes.
    pub is_default: bool,
}

impl Slot {
    pub fn describe(&self) -> String {
        let mut s = format!("Pyxis {}", self.version);
        if self.is_default {
            s.push_str(" (starts by default)");
        }
        if self.bad {
            s.push_str(" (did not start properly)");
        }
        s
    }
}

/// The user's files partition (`pyxis-data`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataState {
    /// No partition labelled `pyxis-data`.
    Missing,
    /// LUKS2, closed: needs the passphrase before anything can touch it.
    Locked,
    /// Readable now (plain, or a LUKS volume that has been opened).
    Open,
}

/// A removable disk partition the user plugged in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsbDevice {
    /// `/dev/sdb1`.
    pub path: String,
    /// Volume label or, failing that, the model: what the user would call it.
    pub name: String,
    pub size_bytes: u64,
    pub fs: String,
}

impl UsbDevice {
    pub fn describe(&self) -> String {
        format!("{} ({}, {})", self.name, human_size(self.size_bytes), self.fs)
    }
}

/// A Pyxis install image found on a USB drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallImage {
    pub version: String,
    pub size_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogSource {
    /// This recovery session.
    Recovery,
    /// The last time Pyxis ran (what went wrong).
    LastBoot,
    /// The one before it.
    PreviousBoot,
}

impl LogSource {
    pub fn label(self) -> &'static str {
        match self {
            LogSource::Recovery => "This recovery session",
            LogSource::LastBoot => "Last time Pyxis started",
            LogSource::PreviousBoot => "The start before that",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FsckOutcome {
    Clean,
    /// Problems were found and fixed.
    Repaired,
    /// Problems remain.
    Damaged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FsckReport {
    pub outcome: FsckOutcome,
    pub detail: String,
}

/// How the root shell is gated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthMode {
    /// A dev image: the shell opens without asking.
    Dev,
    /// The session user's password.
    Password { user: String },
    /// The files are locked, and the account list lives on them: unlock first.
    Locked,
    /// The account has no password, so there is nothing to check against:
    /// refused until one is set (Settings → Users & Lock).
    NoPassword { user: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PasswordCheck {
    Granted,
    Wrong { attempts_left: u32 },
    /// Too many wrong tries: try again in this many seconds.
    Wait { seconds: u64 },
}

/// What a reset or an erase did, for the screen that follows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub lines: Vec<String>,
}

/// How a root shell ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellEnd {
    /// The shell ran and the user left it: carry on.
    Returned,
    /// This program holds the display, so it asked its launcher to run the
    /// shell on the console and start it again: stop now.
    HandedToLauncher,
}

/// Every action behind the menu. Methods block; long ones report progress.
pub trait Backend {
    // ---- what is there ------------------------------------------------
    fn slots(&mut self) -> Result<Vec<Slot>>;
    fn data_state(&mut self) -> Result<DataState>;
    /// Opens the LUKS volume. `Err(Refused)` for a wrong passphrase.
    fn unlock_data(&mut self, passphrase: &str) -> Result<()>;
    fn auth_mode(&mut self) -> Result<AuthMode>;

    // ---- actions ------------------------------------------------------
    /// Starts `entry_id` once, then reboots. Only returns on failure (a real
    /// reboot never comes back).
    fn boot_slot(&mut self, entry_id: &str) -> Result<()>;
    /// Clears the writable `/etc` and `/var/lib/pyxis` except app data and
    /// homes. Needs the data open.
    fn reset_keep_files(&mut self, report: Report) -> Result<Summary>;
    /// Wipes the data partition and makes a fresh, empty one. Works on a
    /// locked volume: the point is that nobody needs the passphrase.
    fn erase_everything(&mut self, report: Report) -> Result<Summary>;
    fn fsck_data(&mut self, report: Report) -> Result<FsckReport>;
    fn usb_devices(&mut self) -> Result<Vec<UsbDevice>>;
    /// Copies homes and app data to a dated folder on the drive.
    fn copy_files_to_usb(&mut self, dev: &UsbDevice, report: Report) -> Result<Summary>;
    /// Looks for a Pyxis install image on the drive.
    fn find_install_image(&mut self, dev: &UsbDevice) -> Result<InstallImage>;
    /// Verifies the image and writes it over the slot that failed (or the
    /// older one), leaving the user's files alone.
    fn reinstall_from_usb(&mut self, dev: &UsbDevice, report: Report) -> Result<Summary>;
    fn boot_logs(&mut self, source: LogSource, max_lines: usize) -> Result<Vec<String>>;
    /// Checks the session user's password. Rate-limited by the backend.
    fn check_password(&mut self, password: &str) -> Result<PasswordCheck>;
    /// Runs a root shell on the console until the user leaves it.
    fn root_shell(&mut self) -> Result<ShellEnd>;
    fn reboot(&mut self) -> Result<()>;
    fn power_off(&mut self) -> Result<()>;
}

/// `1.5 GB`, for screens.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1000.0 && u < UNITS.len() - 1 {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} B")
    } else if v >= 100.0 {
        format!("{v:.0} {}", UNITS[u])
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_like_a_label() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(32_000_000_000), "32.0 GB");
        assert_eq!(human_size(1_500_000), "1.5 MB");
        assert_eq!(human_size(256_000_000_000), "256 GB");
    }

    #[test]
    fn a_slot_says_what_is_wrong_with_it() {
        let s = Slot {
            version: "0.7.0".into(),
            entry_id: "pyxis_0.7.0.efi".into(),
            file: "pyxis_0.7.0+0-3.efi".into(),
            tries_left: Some(0),
            bad: true,
            is_default: false,
        };
        assert_eq!(s.describe(), "Pyxis 0.7.0 (did not start properly)");
    }
}
