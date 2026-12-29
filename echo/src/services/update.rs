//! System updates: `org.pyxis.update` (Alpha 7, plan §4.4).
//!
//! The image is two read-only root slots plus a UKI per slot in the ESP's
//! `/EFI/Linux`. **This service never writes a partition**: it drives
//! `systemd-sysupdate` (`list`, `check-new`, `update`, `--json=short`), whose
//! transfers in the image (`/usr/lib/sysupdate.d/50-root.transfer`,
//! `60-uki.transfer`) fetch, verify (`SHA256SUMS.gpg` against the image's
//! import keyring), write the idle slot and add its UKI with three boot tries.
//! What Echo adds is the policy around that:
//!
//! * where to look (`/etc/pyxis/update.conf`: `base=`, `channel=`), handed to
//!   sysupdate as drop-ins under `/run/sysupdate.d/`;
//! * a state machine the Settings app reads (`getState`) and signals it hears;
//! * the daily check, held off on metered links;
//! * rollback detection: a UKI named `pyxis_<ver>+0-N.efi` has no tries left,
//!   so systemd-boot gave up on it and booted the older slot, and the health
//!   check's `/var/lib/pyxis/update/health/<ver>.json` says why;
//! * [`BOARD`], only in the image of a machine that doesn't start through
//!   systemd-boot: `BOARD apply VERSION` puts the start files sysupdate fetched
//!   where that machine looks, and keeps names with tries as above for us;
//! * history, and which `/etc` overlay files now shadow a file the new image
//!   changed.
//!
//! sysupdate and everything that touches the system sit behind [`Sysupdate`],
//! so the tests run on a fake. `PYXIS_UPDATE_ROOT` puts the files this reads
//! (`etc/`, `proc/cmdline`, `var/lib/pyxis/`, `efi/EFI/Linux`, `run/`) under
//! another directory, as `PYXIS_TIME_ROOT` does for the time service;
//! `PYXIS_UPDATE_ESP` points at the ESP itself and `PYXIS_UPDATE_SYSUPDATE`
//! at the sysupdate binary.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use anyhow::{anyhow, bail, Context, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const UPDATE_IFACE: &str = "org.pyxis.update";
pub const SIGNAL_UPDATE_AVAILABLE: &str = "UpdateAvailable";
pub const SIGNAL_UPDATE_PROGRESS: &str = "UpdateProgress";
pub const SIGNAL_UPDATE_READY: &str = "UpdateReady";
pub const SIGNAL_UPDATE_ROLLED_BACK: &str = "UpdateRolledBack";

pub const CHANNELS: [&str; 3] = ["dev", "beta", "stable"];
const DEFAULT_BASE: &str = "https://updates.pyxis.invalid";
const DEFAULT_CHANNEL: &str = "stable";
/// The transfers whose `[Source] Path=` follows `update.conf`.
const TRANSFERS: [&str; 2] = ["50-root", "60-uki"];
const HISTORY_MAX: usize = 50;
const ETC_FILE_MAX: u64 = 4 * 1024 * 1024;

/// Seconds between automatic checks.
pub const CHECK_INTERVAL_SECS: i64 = 24 * 60 * 60;

// ---------------------------------------------------------------------------
// The runner: everything that touches the system.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Download,
    Write,
    Verify,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Download => "download",
            Phase::Write => "write",
            Phase::Verify => "verify",
        }
    }
}

/// One row of `systemd-sysupdate --json=short list`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct VersionRow {
    pub version: String,
    #[serde(default)]
    pub newest: bool,
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub obsolete: bool,
    #[serde(default)]
    pub protected: bool,
}

/// What the channel's `pyxis_<ver>.json` and the image's size say.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Meta {
    pub notes: Option<String>,
    pub size_bytes: Option<u64>,
}

pub trait Sysupdate: Send + Sync {
    /// The newest version the source offers that isn't installed, if any.
    fn check_new(&self) -> Result<Option<String>>;
    /// Every version sysupdate knows of, installed or available.
    fn list(&self) -> Result<Vec<VersionRow>>;
    /// Fetch `version` into the idle slot and add its boot entry. Blocks;
    /// `progress` gets (phase, 0..1) as sysupdate reports it.
    fn update(&self, version: &str, progress: &mut dyn FnMut(Phase, f64)) -> Result<()>;
    /// Notes and size for `version`, best effort: failures are `None`s.
    fn fetch_meta(&self, base: &str, channel: &str, version: &str) -> Meta;
    /// Is the default connection metered (NetworkManager)? Best effort.
    fn metered(&self) -> bool;
}

/// The real thing: `systemd-sysupdate`, `curl` and `nmcli`.
pub struct CommandSysupdate {
    bin: String,
    board: PathBuf,
}

const BOARD: &str = "/usr/libexec/pyxis/update-board";

impl CommandSysupdate {
    pub fn system() -> Self {
        Self {
            bin: std::env::var("PYXIS_UPDATE_SYSUPDATE")
                .unwrap_or_else(|_| "/usr/lib/systemd/systemd-sysupdate".to_string()),
            board: std::env::var_os("PYXIS_UPDATE_BOARD").map_or_else(|| BOARD.into(), PathBuf::from),
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(&self.bin);
        c.arg("--json=short").args(args).stdin(Stdio::null());
        c
    }
}

/// `check-new` prints the version: with `--json`, systemd 257 prints
/// `{"available":"<ver>"}` (`null` for none), others a JSON string or
/// `{"version":...}`; without, a bare line. Exit status 2 and empty output mean
/// none. JSON that names no version is none, never taken as the version itself.
pub fn parse_check_new(stdout: &str) -> Option<String> {
    let text = stdout.trim();
    if text.is_empty() {
        return None;
    }
    let version = match serde_json::from_str::<Value>(text) {
        Ok(Value::String(s)) => s,
        Ok(Value::Object(o)) => o.get("available").or_else(|| o.get("version")).and_then(|v| v.as_str())?.to_string(),
        Ok(_) => return None,
        Err(_) => text.lines().next().unwrap_or("").trim().to_string(),
    };
    let version = version.trim();
    (!version.is_empty() && !version.contains(char::is_whitespace)).then(|| version.to_string())
}

/// What `list` printed: systemd 257 prints `{"current", "all": [versions]}` and
/// gives each version's flags only to `list <version>`; an array of rows is
/// taken as it is.
#[derive(Debug, PartialEq)]
pub enum Listing {
    Rows(Vec<VersionRow>),
    Versions(Vec<String>),
}

pub fn parse_list(stdout: &str) -> Result<Listing> {
    let text = stdout.trim();
    if text.is_empty() {
        return Ok(Listing::Rows(Vec::new()));
    }
    let value: Value = serde_json::from_str(text).context("sysupdate list did not print JSON")?;
    if value.is_array() {
        return Ok(Listing::Rows(serde_json::from_value(value).context("sysupdate list printed odd rows")?));
    }
    let all = value.get("all").and_then(Value::as_array).context("sysupdate list printed neither rows nor \"all\"")?;
    Ok(Listing::Versions(all.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()))
}

/// `list <version>`: one row, with the version's flags.
pub fn parse_list_version(stdout: &str) -> Result<VersionRow> {
    serde_json::from_str(stdout.trim()).context("sysupdate list <version> did not print a version")
}

/// A `NN%` in one line of sysupdate's stderr, as 0..1.
fn percent_in(line: &str) -> Option<f64> {
    let at = line.find('%')?;
    let digits: String = line[..at]
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    digits.parse::<f64>().ok().map(|p| (p / 100.0).clamp(0.0, 1.0))
}

/// Each line as soon as it is there. sysupdate redraws one with \r when it has a terminal and
/// prints plain ones when it has not; waiting for only one of the two kept the progress at 0%
/// until the end.
fn each_line(from: impl Read, mut f: impl FnMut(&str)) {
    let mut line = Vec::new();
    for byte in BufReader::new(from).bytes().map_while(|b| b.ok()).chain([b'\n']) {
        if byte != b'\r' && byte != b'\n' {
            line.push(byte);
            continue;
        }
        let said = String::from_utf8_lossy(&line);
        if !said.trim().is_empty() {
            f(said.trim());
        }
        line.clear();
    }
}

fn status_error(what: &str, out: &std::process::Output) -> anyhow::Error {
    let stderr = String::from_utf8_lossy(&out.stderr);
    let tail: Vec<&str> = stderr.lines().rev().take(3).collect();
    let tail = tail.into_iter().rev().collect::<Vec<_>>().join("; ");
    anyhow!("{what} failed ({}){}", out.status, if tail.is_empty() { String::new() } else { format!(": {tail}") })
}

impl Sysupdate for CommandSysupdate {
    fn check_new(&self) -> Result<Option<String>> {
        let out = self.command(&["check-new"]).output().with_context(|| format!("running {}", self.bin))?;
        match out.status.code() {
            Some(0) => Ok(parse_check_new(&String::from_utf8_lossy(&out.stdout))),
            Some(2) => Ok(None),
            _ => Err(status_error("systemd-sysupdate check-new", &out)),
        }
    }

    fn list(&self) -> Result<Vec<VersionRow>> {
        let run = |args: &[&str]| -> Result<String> {
            let out = self.command(args).output().with_context(|| format!("running {}", self.bin))?;
            if !out.status.success() {
                return Err(status_error("systemd-sysupdate list", &out));
            }
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        };
        match parse_list(&run(&["list"])?)? {
            Listing::Rows(rows) => Ok(rows),
            Listing::Versions(versions) => versions.iter().map(|v| parse_list_version(&run(&["list", v])?)).collect(),
        }
    }

    fn update(&self, version: &str, progress: &mut dyn FnMut(Phase, f64)) -> Result<()> {
        let mut child = self
            .command(&["update", version])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("running {}", self.bin))?;
        progress(Phase::Download, 0.0);
        let mut tail: Vec<String> = Vec::new();
        if let Some(stderr) = child.stderr.take() {
            // The system comes first and is most of it; the small file after it counts from 0 again.
            let mut far = 0.0;
            each_line(stderr, |line| {
                if let Some(p) = percent_in(line).filter(|p| *p > far && !line.contains("SHA256SUMS")) {
                    far = p;
                    progress(Phase::Download, p);
                }
                tail.push(line.to_string());
                if tail.len() > 5 {
                    tail.remove(0);
                }
            });
        }
        let status = child.wait()?;
        if !status.success() {
            bail!("systemd-sysupdate update failed ({status}): {}", tail.join("; "));
        }
        progress(Phase::Write, 1.0);
        if self.board.is_file() {
            let out = Command::new(&self.board)
                .args(["apply", version])
                .stdin(Stdio::null())
                .output()
                .with_context(|| format!("running {}", self.board.display()))?;
            if !out.status.success() {
                let said = String::from_utf8_lossy(&out.stderr);
                bail!("the start files could not be put in place: {}", said.trim().lines().last().unwrap_or("no reason given"));
            }
        }
        progress(Phase::Verify, 1.0);
        Ok(())
    }

    fn fetch_meta(&self, base: &str, channel: &str, version: &str) -> Meta {
        let url = |file: &str| format!("{}/{}/pyxis_{}.{}", base.trim_end_matches('/'), channel, version, file);
        let notes = fetch_text(&url("json"))
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.get("notes").and_then(|n| n.as_str()).map(str::to_string))
            .map(|n| n.chars().take(4000).collect::<String>())
            .filter(|n| !n.trim().is_empty());
        let size_bytes = content_length(&url("root.raw.xz"));
        Meta { notes, size_bytes }
    }

    fn metered(&self) -> bool {
        let Ok(out) = Command::new("nmcli")
            .args(["-t", "-f", "GENERAL.METERED", "dev", "show"])
            .stdin(Stdio::null())
            .output()
        else {
            return false;
        };
        out.status.success() && nmcli_says_metered(&String::from_utf8_lossy(&out.stdout))
    }
}

/// `GENERAL.METERED:yes` / `guess-yes` on any device.
pub fn nmcli_says_metered(output: &str) -> bool {
    output.lines().any(|l| {
        l.split_once(':').is_some_and(|(k, v)| k == "GENERAL.METERED" && matches!(v.trim(), "yes" | "guess-yes"))
    })
}

fn local_path(url: &str) -> Option<&str> {
    url.strip_prefix("file://").or_else(|| url.starts_with('/').then_some(url))
}

fn fetch_text(url: &str) -> Option<String> {
    if let Some(path) = local_path(url) {
        return fs::read_to_string(path).ok();
    }
    let out = Command::new("curl")
        .args(["-fsSL", "--max-time", "20", "--max-filesize", "65536", url])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn content_length(url: &str) -> Option<u64> {
    if let Some(path) = local_path(url) {
        return fs::metadata(path).ok().map(|m| m.len());
    }
    let out = Command::new("curl")
        .args(["-fsSIL", "--max-time", "20", url])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    // The last Content-Length: redirects send one per hop.
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length").then(|| v.trim().parse::<u64>().ok()).flatten()
        })
        .last()
}

// ---------------------------------------------------------------------------
// Files and names
// ---------------------------------------------------------------------------

/// Where everything is. All under `root` except what the env names.
#[derive(Debug, Clone)]
pub struct Paths {
    pub root: PathBuf,
    /// The ESP's mount point, when known up front (`PYXIS_UPDATE_ESP`).
    pub esp: Option<PathBuf>,
}

impl Paths {
    pub fn system() -> Self {
        Self {
            root: std::env::var_os("PYXIS_UPDATE_ROOT").map(PathBuf::from).unwrap_or_else(|| "/".into()),
            esp: std::env::var_os("PYXIS_UPDATE_ESP").map(PathBuf::from),
        }
    }

    pub fn with_root(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), esp: None }
    }

    pub fn update_dir(&self) -> PathBuf {
        self.root.join("var/lib/pyxis/update")
    }
    fn history(&self) -> PathBuf {
        self.update_dir().join("history.json")
    }
    fn pending(&self) -> PathBuf {
        self.update_dir().join("pending.json")
    }
    fn checks(&self) -> PathBuf {
        self.update_dir().join("state.json")
    }
    fn etc_record(&self) -> PathBuf {
        self.update_dir().join("etc-lower.json")
    }
    fn health_dir(&self) -> PathBuf {
        self.update_dir().join("health")
    }
    fn conf(&self) -> PathBuf {
        self.root.join("etc/pyxis/update.conf")
    }
    /// Where the transfer drop-ins go (`/run/sysupdate.d`).
    fn dropin_root(&self) -> PathBuf {
        self.root.join("run/sysupdate.d")
    }
    fn cmdline(&self) -> PathBuf {
        self.root.join("proc/cmdline")
    }
    fn etc_upper(&self) -> PathBuf {
        self.root.join("var/lib/pyxis/etc/upper")
    }
    /// The overlay's lower layer (the image's own `/etc`), read-only. The
    /// initrd bind-mounts it here; absent, `etcShadowed` is empty.
    fn etc_lower(&self) -> PathBuf {
        self.root.join("run/pyxis/etc-lower")
    }

    /// `<ESP>/EFI/Linux`, if an ESP is mounted anywhere we know of.
    fn uki_dir(&self) -> Option<PathBuf> {
        let candidates: Vec<PathBuf> = match &self.esp {
            Some(esp) => vec![esp.clone()],
            None => ["efi", "boot", "boot/efi"].iter().map(|d| self.root.join(d)).collect(),
        };
        candidates.into_iter().map(|d| d.join("EFI/Linux")).find(|d| d.is_dir())
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Natural order of two version strings: digit runs by value, the rest
/// lexically, and a release after its own pre-release (`1.0` > `1.0-alpha1`).
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    fn split(v: &str) -> (&str, Option<&str>) {
        match v.find(['-', '~']) {
            Some(i) => (&v[..i], Some(&v[i + 1..])),
            None => (v, None),
        }
    }
    fn natural(a: &str, b: &str) -> Ordering {
        fn runs(s: &str) -> Vec<(bool, &str)> {
            let mut out = Vec::new();
            let mut start = 0;
            let bytes = s.as_bytes();
            for i in 1..=bytes.len() {
                if i == bytes.len() || bytes[i].is_ascii_digit() != bytes[start].is_ascii_digit() {
                    out.push((bytes[start].is_ascii_digit(), &s[start..i]));
                    start = i;
                }
            }
            out
        }
        if a.is_empty() || b.is_empty() {
            return a.len().cmp(&b.len());
        }
        let (ra, rb) = (runs(a), runs(b));
        for (x, y) in ra.iter().zip(rb.iter()) {
            let ord = match (x.0, y.0) {
                (true, true) => {
                    let (xs, ys) = (x.1.trim_start_matches('0'), y.1.trim_start_matches('0'));
                    xs.len().cmp(&ys.len()).then_with(|| xs.cmp(ys))
                }
                _ => x.1.cmp(y.1),
            };
            if ord != Ordering::Equal {
                return ord;
            }
        }
        ra.len().cmp(&rb.len())
    }
    let ((core_a, pre_a), (core_b, pre_b)) = (split(a), split(b));
    natural(core_a, core_b).then_with(|| match (pre_a, pre_b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => natural(x, y),
    })
}

/// A UKI in `/EFI/Linux`: `pyxis_<ver>[+<left>[-<done>]].efi`.
#[derive(Debug, Clone, PartialEq)]
pub struct BootEntry {
    pub version: String,
    pub tries_left: Option<u32>,
    pub tries_done: Option<u32>,
    pub file: String,
}

impl BootEntry {
    pub fn parse(file: &str) -> Option<Self> {
        let stem = file.strip_suffix(".efi")?.strip_prefix("pyxis_")?;
        let (version, left, done) = match stem.rsplit_once('+') {
            Some((v, counters)) => {
                let (l, d) = match counters.split_once('-') {
                    Some((l, d)) => (l, Some(d)),
                    None => (counters, None),
                };
                match (l.parse::<u32>(), d.map(str::parse::<u32>)) {
                    (Ok(l), None) => (v, Some(l), None),
                    (Ok(l), Some(Ok(d))) => (v, Some(l), Some(d)),
                    _ => (stem, None, None),
                }
            }
            None => (stem, None, None),
        };
        (!version.is_empty()).then(|| Self {
            version: version.to_string(),
            tries_left: left,
            tries_done: done,
            file: file.to_string(),
        })
    }

    /// Out of tries: systemd-boot will not pick it again.
    pub fn is_bad(&self) -> bool {
        self.tries_left == Some(0)
    }
}

fn read_entries(dir: &Path) -> Vec<BootEntry> {
    let mut entries: Vec<BootEntry> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| BootEntry::parse(&e.file_name().to_string_lossy()))
        .collect();
    entries.sort_by(|a, b| compare_versions(&a.version, &b.version));
    entries
}

/// Write `bytes` to `path` through a temp file and rename.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().ok_or_else(|| anyhow!("{} has no parent", path.display()))?;
    fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.tmp"));
    let mut f = fs::File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))
}

fn read_json<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
    fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    write_atomic(path, &serde_json::to_vec_pretty(value)?)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// ---------------------------------------------------------------------------
// Replies and records
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Available {
    pub version: String,
    /// `null` when the source didn't say.
    pub size_bytes: Option<u64>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RolledBack {
    pub from: String,
    pub to: String,
    pub reason: String,
    pub at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    Checking,
    Downloading,
    Ready,
    Error,
}

impl State {
    fn as_str(self) -> &'static str {
        match self {
            State::Idle => "idle",
            State::Checking => "checking",
            State::Downloading => "downloading",
            State::Ready => "ready",
            State::Error => "error",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HistoryEntry {
    pub version: String,
    pub at: i64,
    /// `installed`, `rolled-back` or `failed`.
    pub result: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct HistoryFile {
    #[serde(default)]
    entries: Vec<HistoryEntry>,
}

/// An update written to the idle slot and waiting for a restart.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Pending {
    version: String,
    at: i64,
    notes: Option<String>,
    #[serde(rename = "sizeBytes")]
    size_bytes: Option<u64>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Checks {
    #[serde(rename = "lastCheck", default)]
    last_check: Option<i64>,
    /// The version `UpdateAvailable` last went out for.
    #[serde(default)]
    announced: Option<String>,
    /// What the last check found: Settings said "Up to date" after every start
    /// until the next day's check, whatever the user had been told.
    #[serde(default)]
    available: Option<Available>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct EtcRecord {
    version: String,
    /// Hash of each regular file in the overlay's lower layer when `version`
    /// first booted, by path relative to `/etc`.
    hashes: BTreeMap<String, String>,
    /// Files the overlay shadows that the image changed on the way to `version`.
    shadowed: Vec<String>,
}

type Notifier = Arc<dyn Fn(&'static str, Value) + Send + Sync>;

struct Inner {
    state: State,
    progress: f64,
    error: Option<String>,
    last_check: Option<i64>,
    available: Option<Available>,
    rolled_back: Option<RolledBack>,
    etc_shadowed: Vec<String>,
    announced: Option<String>,
    last_signalled: (Phase, f64),
}

pub struct UpdateService {
    paths: Paths,
    runner: Arc<dyn Sysupdate>,
    notify: Notifier,
    booted: Mutex<Option<Booted>>,
    inner: Mutex<Inner>,
}

#[derive(Debug, Clone)]
struct Booted {
    version: String,
    slot: &'static str,
}

impl UpdateService {
    pub fn system(notify: Notifier) -> Arc<Self> {
        Self::new(Paths::system(), Arc::new(CommandSysupdate::system()), notify)
    }

    pub fn new(paths: Paths, runner: Arc<dyn Sysupdate>, notify: Notifier) -> Arc<Self> {
        let checks: Checks = read_json(&paths.checks());
        Arc::new(Self {
            paths,
            runner,
            notify,
            booted: Mutex::new(None),
            inner: Mutex::new(Inner {
                state: State::Idle,
                progress: 0.0,
                error: None,
                last_check: checks.last_check,
                available: None,
                rolled_back: None,
                etc_shadowed: Vec::new(),
                announced: checks.announced,
                last_signalled: (Phase::Download, -1.0),
            }),
        })
    }

    // ----- configuration -----

    /// `(base, channel)` from `/etc/pyxis/update.conf`, defaults for what it
    /// doesn't say or says wrongly.
    pub fn config(&self) -> (String, String) {
        let mut base = DEFAULT_BASE.to_string();
        let mut channel = DEFAULT_CHANNEL.to_string();
        if let Ok(text) = fs::read_to_string(self.paths.conf()) {
            for line in text.lines() {
                let line = line.trim();
                if line.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = line.split_once('=') {
                    let v = v.trim().trim_matches('"');
                    match k.trim() {
                        "base" if !v.is_empty() => base = v.trim_end_matches('/').to_string(),
                        "channel" if CHANNELS.contains(&v) => channel = v.to_string(),
                        _ => {}
                    }
                }
            }
        }
        (base, channel)
    }

    fn write_channel(&self, channel: &str) -> Result<()> {
        let path = self.paths.conf();
        let old = fs::read_to_string(&path).unwrap_or_default();
        let mut out = String::new();
        let mut replaced = false;
        for line in old.lines() {
            if line.trim().split_once('=').is_some_and(|(k, _)| k.trim() == "channel") && !line.trim().starts_with('#') {
                if !replaced {
                    out.push_str(&format!("channel={channel}\n"));
                    replaced = true;
                }
            } else {
                out.push_str(line);
                out.push('\n');
            }
        }
        if !replaced {
            out.push_str(&format!("channel={channel}\n"));
        }
        write_atomic(&path, out.as_bytes())
    }

    /// Point sysupdate's transfers at `<base>/<channel>` for this run, as
    /// drop-ins that name only the source: the transfers' own settings stay
    /// the image's.
    fn apply_source(&self, base: &str, channel: &str) -> Result<()> {
        let source = format!("{}/{}", base.trim_end_matches('/'), channel);
        for transfer in TRANSFERS {
            let dir = self.paths.dropin_root().join(format!("{transfer}.transfer.d"));
            write_atomic(&dir.join("50-pyxis-source.conf"), format!("[Source]\nPath={source}\n").as_bytes())
                .with_context(|| format!("writing the sysupdate source for {transfer}"))?;
        }
        Ok(())
    }

    // ----- what is running -----

    fn booted(&self) -> Booted {
        let mut slot = self.booted.lock();
        slot.get_or_insert_with(|| self.read_booted()).clone()
    }

    fn read_booted(&self) -> Booted {
        let cmdline = fs::read_to_string(self.paths.cmdline()).unwrap_or_default();
        let from_cmdline = cmdline
            .split_whitespace()
            .find_map(|t| t.strip_prefix("root=PARTLABEL=pyxis_"))
            .map(str::to_string);
        let version = from_cmdline.clone().or_else(|| {
            let release = fs::read_to_string(self.paths.root.join("usr/lib/os-release"))
                .or_else(|_| fs::read_to_string(self.paths.root.join("etc/os-release")))
                .unwrap_or_default();
            ["IMAGE_VERSION", "VERSION_ID"].iter().find_map(|key| {
                release.lines().find_map(|l| {
                    l.strip_prefix(&format!("{key}=")).map(|v| v.trim().trim_matches('"').to_string())
                })
            })
        });
        let version = version.filter(|v| !v.is_empty()).unwrap_or_else(|| "unknown".to_string());
        // Partition 2 is slot A, 3 is slot B (plan §1).
        let slot = fs::read_link(self.paths.root.join(format!("dev/disk/by-partlabel/pyxis_{version}")))
            .ok()
            .and_then(|t| {
                let name = t.file_name()?.to_string_lossy().into_owned();
                let digits: String = name.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
                match digits.as_str() {
                    "2" => Some("A"),
                    "3" => Some("B"),
                    _ => None,
                }
            })
            .unwrap_or("unknown");
        Booted { version, slot }
    }

    // ----- start-up: what happened across the last restart -----

    /// Work out, from the ESP and the data partition, how the last boot went:
    /// an update that took (`installed`), one that didn't (`rolled-back`), an
    /// update already written and waiting (`ready`), and the `/etc` files the
    /// new image changed under the overlay. Call once before serving.
    pub fn startup(&self) {
        let booted = self.booted();
        self.reconcile_pending(&booted);
        self.detect_rollback(&booted);
        self.restore_available(&booted);
        self.restore_ready(&booted);
        let shadowed = self.refresh_etc_shadowed(&booted);
        self.inner.lock().etc_shadowed = shadowed;
    }

    fn reconcile_pending(&self, booted: &Booted) {
        let Some(pending) = fs::read(self.paths.pending()).ok().and_then(|b| serde_json::from_slice::<Pending>(&b).ok())
        else {
            return;
        };
        match compare_versions(&pending.version, &booted.version) {
            Ordering::Equal => {
                self.record(&pending.version, "installed", None);
                let _ = fs::remove_file(self.paths.pending());
            }
            // Booted something older, and its entry hasn't run out of tries:
            // the restart hasn't happened yet. Left for `restore_ready`.
            _ => {}
        }
    }

    fn detect_rollback(&self, booted: &Booted) {
        let Some(dir) = self.paths.uki_dir() else { return };
        let bad = read_entries(&dir)
            .into_iter()
            .filter(|e| e.is_bad() && compare_versions(&e.version, &booted.version) == Ordering::Greater)
            .last();
        let Some(bad) = bad else { return };
        let health: Value = read_json(&self.paths.health_dir().join(format!("{}.json", bad.version)));
        let failed: Vec<String> = health
            .get("failed")
            .and_then(|f| f.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        let reason = if failed.is_empty() {
            "the new version did not finish starting".to_string()
        } else {
            let detail = health.get("detail").and_then(|d| d.as_str()).unwrap_or("");
            let base = format!("health check failed: {}", failed.join(", "));
            if detail.is_empty() { base } else { format!("{base} ({})", crate::actions::sanitize(detail)) }
        };
        let at = match health.get("at") {
            Some(Value::Number(n)) => n.as_i64(),
            Some(Value::String(s)) => chrono::DateTime::parse_from_rfc3339(s).ok().map(|t| t.timestamp_millis()),
            _ => None,
        }
        .or_else(|| {
            fs::metadata(dir.join(&bad.file))
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
        })
        .unwrap_or_else(now_ms);
        let rolled = RolledBack { from: bad.version.clone(), to: booted.version.clone(), reason: reason.clone(), at };
        let first_time = self.record(&bad.version, "rolled-back", Some(reason.clone()));
        let _ = fs::remove_file(self.paths.pending());
        self.inner.lock().rolled_back = Some(rolled);
        if first_time {
            (self.notify)(
                SIGNAL_UPDATE_ROLLED_BACK,
                json!({ "from": bad.version, "to": booted.version, "reason": reason }),
            );
        }
    }

    /// What was found before this start, unless this start is of it.
    fn restore_available(&self, booted: &Booted) {
        let checks: Checks = read_json(&self.paths.checks());
        self.inner.lock().available =
            checks.available.filter(|a| compare_versions(&a.version, &booted.version) == Ordering::Greater);
    }

    /// An update in the idle slot with tries left, found at start: `ready`.
    fn restore_ready(&self, booted: &Booted) {
        let Some(dir) = self.paths.uki_dir() else { return };
        let newest = read_entries(&dir)
            .into_iter()
            .filter(|e| !e.is_bad() && compare_versions(&e.version, &booted.version) == Ordering::Greater)
            .last();
        let Some(entry) = newest else { return };
        let pending: Pending = read_json(&self.paths.pending());
        let (notes, size_bytes) =
            if pending.version == entry.version { (pending.notes, pending.size_bytes) } else { (None, None) };
        let mut inner = self.inner.lock();
        inner.available = Some(Available { version: entry.version, size_bytes, notes });
        inner.state = State::Ready;
        inner.progress = 1.0;
    }

    fn refresh_etc_shadowed(&self, booted: &Booted) -> Vec<String> {
        let lower = self.paths.etc_lower();
        let upper = self.paths.etc_upper();
        if !lower.is_dir() {
            return Vec::new();
        }
        let record_path = self.paths.etc_record();
        let record: Option<EtcRecord> =
            fs::read(&record_path).ok().and_then(|b| serde_json::from_slice(&b).ok());
        match record {
            Some(r) if r.version == booted.version => {
                // Same version as when it was worked out: only what the user
                // has since reverted (deleted from the upper layer) drops out.
                r.shadowed.into_iter().filter(|p| upper_has(&upper, p)).collect()
            }
            old => {
                let hashes = hash_tree(&lower);
                let shadowed = match &old {
                    Some(old) => {
                        let mut files = Vec::new();
                        collect_files(&upper, &upper, &mut files);
                        files
                            .into_iter()
                            .filter(|rel| match hashes.get(rel) {
                                Some(now) => old.hashes.get(rel) != Some(now),
                                None => false,
                            })
                            .map(|rel| format!("/etc/{rel}"))
                            .collect::<Vec<_>>()
                    }
                    // First run: nothing to compare with yet, only a baseline.
                    None => Vec::new(),
                };
                let mut shadowed = shadowed;
                shadowed.sort();
                let new = EtcRecord { version: booted.version.clone(), hashes, shadowed: shadowed.clone() };
                if let Err(e) = write_json(&record_path, &new) {
                    tracing::warn!("update: can't record the /etc baseline: {e:#}");
                }
                shadowed
            }
        }
    }

    // ----- history -----

    /// Append an entry unless the same (version, result) is already last
    /// recorded. Returns whether it was new.
    fn record(&self, version: &str, result: &str, detail: Option<String>) -> bool {
        let path = self.paths.history();
        let mut file: HistoryFile = read_json(&path);
        if file.entries.iter().any(|e| e.version == version && e.result == result && result != "failed") {
            return false;
        }
        file.entries.push(HistoryEntry { version: version.to_string(), at: now_ms(), result: result.to_string(), detail });
        let excess = file.entries.len().saturating_sub(HISTORY_MAX);
        file.entries.drain(..excess);
        if let Err(e) = write_json(&path, &file) {
            tracing::warn!("update: can't write the history: {e:#}");
        }
        true
    }

    pub fn get_history(&self) -> Value {
        let mut file: HistoryFile = read_json(&self.paths.history());
        file.entries.reverse(); // newest first
        json!({ "entries": file.entries })
    }

    // ----- the methods -----

    pub fn get_state(&self) -> Value {
        let booted = self.booted();
        let (_, channel) = self.config();
        let inner = self.inner.lock();
        json!({
            "current": { "version": booted.version, "channel": channel, "slot": booted.slot },
            "available": inner.available,
            "state": inner.state.as_str(),
            "progress": inner.progress,
            "error": inner.error,
            "lastCheck": inner.last_check,
            "rolledBack": inner.rolled_back,
            "etcShadowed": inner.etc_shadowed,
        })
    }

    /// `check`: ask sysupdate whether the channel has something newer. Blocks.
    pub fn check(&self) -> Result<Value> {
        {
            let mut inner = self.inner.lock();
            match inner.state {
                State::Checking => bail!("a check is already running"),
                State::Downloading => bail!("an update is downloading"),
                State::Ready => return Ok(json!({ "available": inner.available })),
                State::Idle | State::Error => {}
            }
            inner.state = State::Checking;
            inner.error = None;
        }
        match self.check_inner() {
            Ok(available) => {
                let mut inner = self.inner.lock();
                inner.state = State::Idle;
                inner.available = available.clone();
                Ok(json!({ "available": available }))
            }
            Err(e) => {
                let mut inner = self.inner.lock();
                inner.state = State::Error;
                inner.error = Some(format!("{e:#}"));
                Err(e)
            }
        }
    }

    fn check_inner(&self) -> Result<Option<Available>> {
        let booted = self.booted();
        let (base, channel) = self.config();
        self.apply_source(&base, &channel)?;
        let found = self.runner.check_new().context("checking for updates")?;
        // A version sysupdate already lists as installed (this slot, or the
        // other one) isn't an update, whatever check-new made of it.
        let found = found.filter(|v| {
            compare_versions(v, &booted.version) == Ordering::Greater
                && !self
                    .runner
                    .list()
                    .map(|rows| rows.iter().any(|r| &r.version == v && r.installed))
                    .unwrap_or(false)
        });
        let now = now_ms();
        let available = found.map(|version| {
            let meta = self.runner.fetch_meta(&base, &channel, &version);
            Available { version, size_bytes: meta.size_bytes, notes: meta.notes }
        });
        let announce = {
            let mut inner = self.inner.lock();
            inner.last_check = Some(now);
            inner.available = available.clone();
            match &available {
                Some(a) if inner.announced.as_deref() != Some(a.version.as_str()) => {
                    inner.announced = Some(a.version.clone());
                    Some(a.version.clone())
                }
                _ => None,
            }
        };
        self.save_checks();
        if let Some(version) = announce {
            (self.notify)(SIGNAL_UPDATE_AVAILABLE, json!({ "version": version }));
        }
        Ok(available)
    }

    fn save_checks(&self) {
        let inner = self.inner.lock();
        let checks = Checks {
            last_check: inner.last_check,
            announced: inner.announced.clone(),
            available: inner.available.clone(),
        };
        drop(inner);
        if let Err(e) = write_json(&self.paths.checks(), &checks) {
            tracing::warn!("update: can't record the last check: {e:#}");
        }
    }

    /// `download`: write the update into the idle slot and set it to boot
    /// with three tries. Blocks until it is done. The root-access dialog has
    /// already been answered by the time this runs.
    pub fn download(&self) -> Result<Value> {
        {
            let inner = self.inner.lock();
            match inner.state {
                State::Ready => return Ok(json!({ "ok": true })),
                State::Checking => bail!("a check is running"),
                State::Downloading => bail!("an update is already downloading"),
                State::Idle | State::Error => {}
            }
        }
        if self.inner.lock().available.is_none() {
            self.check()?;
        }
        let Some(available) = self.inner.lock().available.clone() else {
            bail!("there is no update to download");
        };
        let (base, channel) = self.config();
        {
            let mut inner = self.inner.lock();
            inner.state = State::Downloading;
            inner.progress = 0.0;
            inner.error = None;
            inner.last_signalled = (Phase::Download, -1.0);
        }
        let outcome = self
            .apply_source(&base, &channel)
            .and_then(|_| {
                self.runner.update(&available.version, &mut |phase, p| self.on_progress(phase, p))
            })
            .and_then(|_| self.confirm_entry(&available.version));
        match outcome {
            Ok(()) => {
                let pending = Pending {
                    version: available.version.clone(),
                    at: now_ms(),
                    notes: available.notes.clone(),
                    size_bytes: available.size_bytes,
                };
                if let Err(e) = write_json(&self.paths.pending(), &pending) {
                    tracing::warn!("update: can't record the pending update: {e:#}");
                }
                {
                    let mut inner = self.inner.lock();
                    inner.state = State::Ready;
                    inner.progress = 1.0;
                }
                (self.notify)(SIGNAL_UPDATE_READY, json!({ "version": available.version }));
                Ok(json!({ "ok": true }))
            }
            Err(e) => {
                let text = format!("{e:#}");
                self.record(&available.version, "failed", Some(text.clone()));
                let mut inner = self.inner.lock();
                inner.state = State::Error;
                inner.progress = 0.0;
                inner.error = Some(text);
                Err(e)
            }
        }
    }

    /// The UKI for `version` is in the ESP with tries to spend. Not checked
    /// when no ESP is mounted where we can see (a dev run).
    fn confirm_entry(&self, version: &str) -> Result<()> {
        let Some(dir) = self.paths.uki_dir() else {
            tracing::warn!("update: no ESP mounted, not checking that {version} has a boot entry");
            return Ok(());
        };
        let ok = read_entries(&dir).iter().any(|e| e.version == version && !e.is_bad());
        if ok {
            Ok(())
        } else {
            bail!("sysupdate finished but the boot entry for {version} is missing from the ESP")
        }
    }

    fn on_progress(&self, phase: Phase, p: f64) {
        let p = p.clamp(0.0, 1.0);
        let send = {
            let mut inner = self.inner.lock();
            let (last_phase, last) = inner.last_signalled;
            let changed = phase != last_phase || (p - last).abs() >= 0.01 || p >= 1.0 && last < 1.0;
            if changed {
                inner.last_signalled = (phase, p);
                inner.progress = p;
            }
            changed
        };
        if send {
            (self.notify)(SIGNAL_UPDATE_PROGRESS, json!({ "phase": phase.as_str(), "progress": p }));
        }
    }

    /// `setChannel`: the channel `update.conf` names, which the next check
    /// uses. An update already written to the idle slot stays ready.
    pub fn set_channel(&self, channel: &str) -> Result<Value> {
        if !CHANNELS.contains(&channel) {
            bail!("unknown channel {channel:?}; the channels are {}", CHANNELS.join(", "));
        }
        {
            let inner = self.inner.lock();
            if matches!(inner.state, State::Checking | State::Downloading) {
                bail!("can't change the channel while an update is being fetched");
            }
        }
        self.write_channel(channel)?;
        let mut inner = self.inner.lock();
        if inner.state != State::Ready {
            inner.available = None;
            inner.state = State::Idle;
            inner.error = None;
            inner.announced = None;
        }
        drop(inner);
        self.save_checks();
        Ok(json!({ "ok": true }))
    }

    // ----- the daily check -----

    /// Seconds until the next automatic check is due.
    pub fn seconds_until_due(&self) -> u64 {
        let last = self.inner.lock().last_check;
        match last {
            Some(at) => ((at + CHECK_INTERVAL_SECS * 1000 - now_ms()) / 1000).max(0) as u64,
            None => 0,
        }
    }

    /// One automatic check: not on a metered link, not while busy, and a
    /// failure is logged, not shown (Settings shows the last manual one).
    /// Returns the version to tell the user about: each only once, and never one
    /// they found with Settings' own Check.
    pub fn automatic_check(&self) -> Option<String> {
        if self.runner.metered() {
            tracing::info!("update: metered connection, skipping the daily check");
            return None;
        }
        let before = self.inner.lock().announced.clone();
        match self.check() {
            Ok(v) => {
                let found = v["available"]["version"].as_str().map(str::to_owned);
                tracing::info!("update: daily check: {}", found.as_deref().unwrap_or("nothing new"));
                return found.filter(|v| before.as_ref() != Some(v));
            }
            Err(e) => {
                tracing::warn!("update: daily check failed: {e:#}");
                // Don't leave the error up for a check the user didn't ask for.
                let mut inner = self.inner.lock();
                if inner.state == State::Error {
                    inner.state = State::Idle;
                    inner.error = None;
                }
            }
        }
        None
    }
}

// ---------------------------------------------------------------------------
// /etc overlay helpers
// ---------------------------------------------------------------------------

fn upper_has(upper: &Path, shadowed: &str) -> bool {
    let rel = shadowed.strip_prefix("/etc/").unwrap_or(shadowed);
    fs::symlink_metadata(upper.join(rel)).is_ok()
}

/// Relative paths of regular files and symlinks under `dir` (overlayfs
/// whiteouts are character devices and are left out).
fn collect_files(base: &Path, dir: &Path, out: &mut Vec<String>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if kind.is_dir() {
            collect_files(base, &path, out);
        } else if kind.is_file() || kind.is_symlink() {
            if let Ok(rel) = path.strip_prefix(base) {
                out.push(rel.to_string_lossy().into_owned());
            }
        }
    }
}

fn hash_tree(dir: &Path) -> BTreeMap<String, String> {
    let mut files = Vec::new();
    collect_files(dir, dir, &mut files);
    files
        .into_iter()
        .filter_map(|rel| {
            let path = dir.join(&rel);
            let meta = fs::symlink_metadata(&path).ok()?;
            let digest = if meta.file_type().is_symlink() {
                Sha256::digest(format!("link:{}", fs::read_link(&path).ok()?.to_string_lossy()).as_bytes())
            } else if meta.len() <= ETC_FILE_MAX {
                Sha256::digest(fs::read(&path).ok()?)
            } else {
                Sha256::digest(format!("size:{}", meta.len()).as_bytes())
            };
            Some((rel, hex(&digest)))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

    #[derive(Default)]
    struct Fake {
        newest: Mutex<Option<String>>,
        installed: Mutex<Vec<String>>,
        check_error: Mutex<Option<String>>,
        update_error: Mutex<Option<String>>,
        metered: Mutex<bool>,
        meta: Mutex<Meta>,
        /// Where `update` drops the new UKI, like sysupdate's 60-uki.transfer.
        esp_linux: Mutex<Option<PathBuf>>,
        updates: AtomicUsize,
        checks: AtomicUsize,
    }

    impl Sysupdate for Fake {
        fn check_new(&self) -> Result<Option<String>> {
            self.checks.fetch_add(1, AtomicOrdering::SeqCst);
            if let Some(e) = self.check_error.lock().clone() {
                bail!(e);
            }
            Ok(self.newest.lock().clone())
        }
        fn list(&self) -> Result<Vec<VersionRow>> {
            let mut rows: Vec<VersionRow> = self
                .installed
                .lock()
                .iter()
                .map(|v| VersionRow { version: v.clone(), installed: true, ..Default::default() })
                .collect();
            if let Some(v) = self.newest.lock().clone() {
                rows.push(VersionRow { version: v, available: true, newest: true, ..Default::default() });
            }
            Ok(rows)
        }
        fn update(&self, version: &str, progress: &mut dyn FnMut(Phase, f64)) -> Result<()> {
            self.updates.fetch_add(1, AtomicOrdering::SeqCst);
            progress(Phase::Download, 0.0);
            progress(Phase::Download, 0.5);
            if let Some(e) = self.update_error.lock().clone() {
                bail!(e);
            }
            progress(Phase::Download, 1.0);
            progress(Phase::Write, 1.0);
            progress(Phase::Verify, 1.0);
            if let Some(dir) = self.esp_linux.lock().clone() {
                fs::write(dir.join(format!("pyxis_{version}+3.efi")), b"uki").unwrap();
            }
            Ok(())
        }
        fn fetch_meta(&self, _: &str, _: &str, _: &str) -> Meta {
            self.meta.lock().clone()
        }
        fn metered(&self) -> bool {
            *self.metered.lock()
        }
    }

    struct Rig {
        root: tempfile::TempDir,
        fake: Arc<Fake>,
        signals: Arc<Mutex<Vec<(&'static str, Value)>>>,
        service: Arc<UpdateService>,
    }

    fn rig_with(booted: &str, setup: impl FnOnce(&Path)) -> Rig {
        let root = tempfile::tempdir().unwrap();
        let p = root.path();
        fs::create_dir_all(p.join("proc")).unwrap();
        fs::write(p.join("proc/cmdline"), format!("quiet root=PARTLABEL=pyxis_{booted} ro\n")).unwrap();
        fs::create_dir_all(p.join("efi/EFI/Linux")).unwrap();
        fs::write(p.join("efi/EFI/Linux").join(format!("pyxis_{booted}.efi")), b"uki").unwrap();
        fs::create_dir_all(p.join("etc/pyxis")).unwrap();
        setup(p);
        let fake = Arc::new(Fake::default());
        *fake.esp_linux.lock() = Some(p.join("efi/EFI/Linux"));
        let signals = Arc::new(Mutex::new(Vec::new()));
        let sink = signals.clone();
        let service = UpdateService::new(
            Paths::with_root(p),
            fake.clone(),
            Arc::new(move |name, body| sink.lock().push((name, body))),
        );
        Rig { root, fake, signals, service }
    }

    fn rig(booted: &str) -> Rig {
        rig_with(booted, |_| {})
    }

    fn names(rig: &Rig) -> Vec<&'static str> {
        rig.signals.lock().iter().map(|(n, _)| *n).collect()
    }

    #[test]
    fn versions_order_naturally_and_a_release_beats_its_prerelease() {
        use Ordering::*;
        assert_eq!(compare_versions("0.7.0-alpha1", "0.6.0-alpha6"), Greater);
        assert_eq!(compare_versions("0.6.0-alpha10", "0.6.0-alpha9"), Greater);
        assert_eq!(compare_versions("0.10.0", "0.9.0"), Greater);
        assert_eq!(compare_versions("1.0.0", "1.0.0-rc1"), Greater);
        assert_eq!(compare_versions("1.0.0-rc1", "1.0.0-alpha3"), Greater);
        assert_eq!(compare_versions("0.6.0-alpha6", "0.6.0-alpha6"), Equal);
        assert_eq!(compare_versions("1.2", "1.2.1"), Less);
        assert_eq!(compare_versions("0.8.0-alpha8.1", "0.8.0-alpha8"), Greater);
    }

    #[test]
    fn boot_entries_parse_their_counters() {
        let e = BootEntry::parse("pyxis_0.7.0-alpha1+0-3.efi").unwrap();
        assert_eq!((e.version.as_str(), e.tries_left, e.tries_done), ("0.7.0-alpha1", Some(0), Some(3)));
        assert!(e.is_bad());
        let e = BootEntry::parse("pyxis_0.7.0+2.efi").unwrap();
        assert_eq!((e.tries_left, e.tries_done, e.is_bad()), (Some(2), None, false));
        let e = BootEntry::parse("pyxis_0.6.0-alpha6.efi").unwrap();
        assert_eq!((e.version.as_str(), e.tries_left), ("0.6.0-alpha6", None));
        assert!(BootEntry::parse("pyxis-recovery.efi").is_none());
        assert!(BootEntry::parse("pyxis_0.7.0.conf").is_none());
    }

    #[test]
    fn sysupdate_output_is_parsed() {
        assert_eq!(parse_check_new("\"0.7.0\"\n").as_deref(), Some("0.7.0"));
        assert_eq!(parse_check_new("0.7.0-alpha1\n").as_deref(), Some("0.7.0-alpha1"));
        assert_eq!(parse_check_new("{\"version\":\"0.8.0\"}").as_deref(), Some("0.8.0"));
        // systemd 257 (trixie), as printed on a device.
        assert_eq!(parse_check_new("{\"available\":\"0.6.0-alpha6.1\"}\n").as_deref(), Some("0.6.0-alpha6.1"));
        assert_eq!(parse_check_new("{\"available\":null}"), None);
        assert_eq!(parse_check_new("{}"), None);
        assert_eq!(parse_check_new("  \n"), None);
        assert_eq!(parse_check_new("No update available at all"), None);
        let Listing::Rows(rows) = parse_list(
            r#"[{"version":"0.7.0","newest":true,"available":true,"installed":false,"obsolete":false,"protected":false},
                {"version":"0.6.0-alpha6","newest":false,"available":true,"installed":true}]"#,
        )
        .unwrap() else {
            panic!("rows")
        };
        assert_eq!(rows.len(), 2);
        assert!(rows[0].newest && !rows[0].installed);
        assert!(rows[1].installed);
        assert!(parse_list("not json").is_err());
        assert_eq!(
            parse_list(r#"{"current":"0.6.0-alpha6","all":["0.6.0-alpha6.1","0.6.0-alpha6"],"appstreamUrls":[]}"#).unwrap(),
            Listing::Versions(vec!["0.6.0-alpha6.1".into(), "0.6.0-alpha6".into()])
        );
        let row = parse_list_version(
            r#"{"version":"0.6.0-alpha6","newest":true,"available":false,"installed":true,"obsolete":false,"protected":true,"incomplete":false,"changelogUrls":[],"contents":[]}"#,
        )
        .unwrap();
        assert!(row.installed && row.protected && !row.available);
        assert_eq!(percent_in("Downloading... 42% done"), Some(0.42));
        assert_eq!(percent_in("no number"), None);
        assert!(nmcli_says_metered("GENERAL.METERED:no\nGENERAL.METERED:guess-yes\n"));
        assert!(!nmcli_says_metered("GENERAL.METERED:no\nGENERAL.METERED:unknown\n"));
    }

    #[test]
    fn progress_is_told_while_the_download_runs() {
        let dir = tempfile::tempdir().unwrap();
        let (bin, seen) = (dir.path().join("sysupdate"), dir.path().join("seen"));
        // Goes on only once it was heard: at the end of the download is too late.
        let text = format!(
            "#!/bin/sh\necho 'Got 99% of SHA256SUMS.' >&2; echo 'Got 40% of it.' >&2\nfor i in $(seq 1 50); do [ -e {0} ] && break; sleep 0.1; done\n[ -e {0} ] || exit 1\nprintf 'Got 70%% of it.\\rGot 90%% of it.\\nGot 5%% of the next.' >&2\n",
            seen.display()
        );
        fs::write(&bin, text).unwrap();
        fs::set_permissions(&bin, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let runner = CommandSysupdate { bin: bin.to_string_lossy().into_owned(), board: dir.path().join("none") };
        let mut told = Vec::new();
        runner
            .update("2", &mut |phase, p| {
                if phase.as_str() == Phase::Download.as_str() {
                    told.push(p);
                }
                if p == 0.4 {
                    fs::write(&seen, "").unwrap();
                }
            })
            .unwrap();
        assert_eq!(told, [0.0, 0.4, 0.7, 0.9]);
    }

    #[test]
    fn a_machine_with_its_own_start_files_puts_them_in_place_after_the_download() {
        let dir = tempfile::tempdir().unwrap();
        let script = |name: &str, text: &str| {
            let path = dir.path().join(name);
            fs::write(&path, format!("#!/bin/sh\ncd {}\n{text}\n", dir.path().display())).unwrap();
            fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            path
        };
        let bin = script("sysupdate", "echo \"$*\" >> ran").to_string_lossy().into_owned();
        let ran = || fs::read_to_string(dir.path().join("ran")).unwrap();
        let pc = CommandSysupdate { bin: bin.clone(), board: dir.path().join("none") };
        pc.update("2", &mut |_, _| {}).unwrap();
        assert_eq!(ran(), "--json=short update 2\n");
        let tablet = CommandSysupdate { bin, board: script("board", "echo \"board $*\" >> ran") };
        tablet.update("3", &mut |_, _| {}).unwrap();
        assert!(ran().ends_with("update 3\nboard apply 3\n"), "{}", ran());
        script("board", "echo first >&2; echo 'the start-up partition is too full' >&2; exit 1");
        let err = tablet.update("4", &mut |_, _| {}).unwrap_err().to_string();
        assert!(err.ends_with("in place: the start-up partition is too full"), "{err}");
    }

    #[test]
    fn a_fresh_service_is_idle_and_names_what_is_booted() {
        let r = rig("0.6.0-alpha6");
        r.service.startup();
        let s = r.service.get_state();
        assert_eq!(s["current"]["version"], "0.6.0-alpha6");
        assert_eq!(s["current"]["channel"], "stable");
        assert_eq!(s["state"], "idle");
        assert_eq!(s["available"], Value::Null);
        assert_eq!(s["lastCheck"], Value::Null);
        assert_eq!(s["rolledBack"], Value::Null);
        assert_eq!(s["etcShadowed"], json!([]));
        assert_eq!(s["error"], Value::Null);
        assert_eq!(r.service.get_history(), json!({"entries": []}));
    }

    #[test]
    fn the_booted_version_falls_back_to_os_release() {
        let r = rig_with("x", |p| {
            fs::write(p.join("proc/cmdline"), "quiet ro\n").unwrap();
            fs::create_dir_all(p.join("usr/lib")).unwrap();
            fs::write(p.join("usr/lib/os-release"), "NAME=Pyxis\nIMAGE_VERSION=0.6.0-alpha6\n").unwrap();
        });
        assert_eq!(r.service.get_state()["current"]["version"], "0.6.0-alpha6");
    }

    #[test]
    fn the_slot_follows_the_partition_the_label_names() {
        let r = rig_with("0.6.0", |p| {
            fs::create_dir_all(p.join("dev/disk/by-partlabel")).unwrap();
            std::os::unix::fs::symlink("../../vda3", p.join("dev/disk/by-partlabel/pyxis_0.6.0")).unwrap();
        });
        assert_eq!(r.service.get_state()["current"]["slot"], "B");
    }

    #[test]
    fn check_finds_an_update_and_says_so_once() {
        let r = rig("0.6.0-alpha6");
        *r.fake.newest.lock() = Some("0.7.0-alpha1".into());
        *r.fake.meta.lock() = Meta { notes: Some("Faster boot.".into()), size_bytes: Some(900_000_000) };
        let reply = r.service.check().unwrap();
        assert_eq!(
            reply,
            json!({"available": {"version": "0.7.0-alpha1", "sizeBytes": 900000000u64, "notes": "Faster boot."}})
        );
        let s = r.service.get_state();
        assert_eq!(s["state"], "idle");
        assert_eq!(s["available"]["version"], "0.7.0-alpha1");
        assert!(s["lastCheck"].as_i64().unwrap() > 0);
        // A second check for the same version doesn't announce it again.
        r.service.check().unwrap();
        assert_eq!(names(&r), vec![SIGNAL_UPDATE_AVAILABLE]);
        assert_eq!(r.signals.lock()[0].1, json!({"version": "0.7.0-alpha1"}));
    }

    #[test]
    fn check_with_nothing_new_is_null_and_records_the_time() {
        let r = rig("0.6.0-alpha6");
        assert_eq!(r.service.check().unwrap(), json!({"available": null}));
        assert!(r.service.get_state()["lastCheck"].as_i64().is_some());
        assert!(names(&r).is_empty());
    }

    #[test]
    fn an_old_or_installed_version_is_not_an_update() {
        let r = rig("0.7.0");
        *r.fake.newest.lock() = Some("0.6.0".into());
        assert_eq!(r.service.check().unwrap(), json!({"available": null}));
        *r.fake.newest.lock() = Some("0.8.0".into());
        r.fake.installed.lock().push("0.8.0".into());
        assert_eq!(r.service.check().unwrap(), json!({"available": null}));
    }

    #[test]
    fn a_failed_check_is_an_error_state_the_next_check_clears() {
        let r = rig("0.6.0");
        *r.fake.check_error.lock() = Some("could not reach the server".into());
        let err = r.service.check().unwrap_err();
        assert!(format!("{err:#}").contains("could not reach"));
        let s = r.service.get_state();
        assert_eq!(s["state"], "error");
        assert!(s["error"].as_str().unwrap().contains("could not reach"));
        assert_eq!(s["lastCheck"], Value::Null);
        *r.fake.check_error.lock() = None;
        r.service.check().unwrap();
        let s = r.service.get_state();
        assert_eq!((s["state"].as_str(), s["error"].clone()), (Some("idle"), Value::Null));
    }

    #[test]
    fn check_points_sysupdate_at_the_configured_source() {
        let r = rig_with("0.6.0", |p| {
            fs::write(p.join("etc/pyxis/update.conf"), "# test\nbase=http://10.0.2.2:8123/\nchannel=dev\n").unwrap();
        });
        r.service.check().unwrap();
        for t in TRANSFERS {
            let f = r.root.path().join(format!("run/sysupdate.d/{t}.transfer.d/50-pyxis-source.conf"));
            assert_eq!(fs::read_to_string(f).unwrap(), "[Source]\nPath=http://10.0.2.2:8123/dev\n");
        }
        assert_eq!(r.service.get_state()["current"]["channel"], "dev");
    }

    #[test]
    fn download_writes_the_slot_and_ends_ready() {
        let r = rig("0.6.0-alpha6");
        *r.fake.newest.lock() = Some("0.7.0-alpha1".into());
        // download checks first when nothing was found yet.
        assert_eq!(r.service.download().unwrap(), json!({"ok": true}));
        let s = r.service.get_state();
        assert_eq!(s["state"], "ready");
        assert_eq!(s["progress"], 1.0);
        assert_eq!(s["available"]["version"], "0.7.0-alpha1");
        let n = names(&r);
        assert_eq!(n.first(), Some(&SIGNAL_UPDATE_AVAILABLE));
        assert_eq!(n.last(), Some(&SIGNAL_UPDATE_READY));
        let phases: Vec<String> = r
            .signals
            .lock()
            .iter()
            .filter(|(n, _)| *n == SIGNAL_UPDATE_PROGRESS)
            .map(|(_, b)| b["phase"].as_str().unwrap().to_string())
            .collect();
        assert!(phases.contains(&"download".into()) && phases.contains(&"write".into()) && phases.contains(&"verify".into()), "{phases:?}");
        // Ready is idempotent and doesn't run sysupdate again.
        assert_eq!(r.service.download().unwrap(), json!({"ok": true}));
        assert_eq!(r.fake.updates.load(AtomicOrdering::SeqCst), 1);
        // check while ready returns what is ready.
        assert_eq!(r.service.check().unwrap()["available"]["version"], "0.7.0-alpha1");
        assert!(r.root.path().join("var/lib/pyxis/update/pending.json").exists());
    }

    #[test]
    fn download_with_nothing_to_download_says_so() {
        let r = rig("0.6.0");
        let err = r.service.download().unwrap_err();
        assert!(format!("{err}").contains("no update"), "{err}");
        assert_eq!(r.fake.updates.load(AtomicOrdering::SeqCst), 0);
    }

    #[test]
    fn a_failed_download_is_an_error_and_a_history_entry() {
        let r = rig("0.6.0");
        *r.fake.newest.lock() = Some("0.7.0".into());
        *r.fake.update_error.lock() = Some("no space left in the slot".into());
        assert!(r.service.download().is_err());
        let s = r.service.get_state();
        assert_eq!(s["state"], "error");
        assert!(s["error"].as_str().unwrap().contains("no space"));
        let h = r.service.get_history();
        assert_eq!(h["entries"][0]["version"], "0.7.0");
        assert_eq!(h["entries"][0]["result"], "failed");
        assert!(h["entries"][0]["detail"].as_str().unwrap().contains("no space"));
        // And it can be tried again.
        *r.fake.update_error.lock() = None;
        assert_eq!(r.service.download().unwrap(), json!({"ok": true}));
    }

    #[test]
    fn a_download_whose_boot_entry_never_appeared_is_a_failure() {
        let r = rig("0.6.0");
        *r.fake.newest.lock() = Some("0.7.0".into());
        *r.fake.esp_linux.lock() = None; // sysupdate "succeeds" and writes no UKI
        let err = r.service.download().unwrap_err();
        assert!(format!("{err:#}").contains("boot entry"), "{err:#}");
        assert_eq!(r.service.get_state()["state"], "error");
    }

    #[test]
    fn set_channel_validates_writes_and_forgets_the_old_channels_update() {
        let r = rig_with("0.6.0", |p| {
            fs::write(p.join("etc/pyxis/update.conf"), "base=http://x\nchannel=stable\n").unwrap();
        });
        *r.fake.newest.lock() = Some("0.7.0".into());
        r.service.check().unwrap();
        assert!(r.service.get_state()["available"].is_object());
        assert!(r.service.set_channel("nightly").is_err());
        assert!(r.service.set_channel("").is_err());
        assert_eq!(r.service.set_channel("beta").unwrap(), json!({"ok": true}));
        let conf = fs::read_to_string(r.root.path().join("etc/pyxis/update.conf")).unwrap();
        assert_eq!(conf, "base=http://x\nchannel=beta\n");
        let s = r.service.get_state();
        assert_eq!(s["current"]["channel"], "beta");
        assert_eq!(s["available"], Value::Null);
    }

    #[test]
    fn set_channel_creates_the_file_when_there_is_none() {
        let r = rig("0.6.0");
        r.service.set_channel("dev").unwrap();
        assert_eq!(fs::read_to_string(r.root.path().join("etc/pyxis/update.conf")).unwrap(), "channel=dev\n");
    }

    #[test]
    fn a_ready_update_survives_a_restart_and_becomes_installed_once_booted() {
        let r = rig("0.6.0");
        *r.fake.newest.lock() = Some("0.7.0".into());
        r.service.download().unwrap();

        // The service restarts (Echo restarts, same boot): still ready.
        let again = UpdateService::new(Paths::with_root(r.root.path()), r.fake.clone(), Arc::new(|_, _| {}));
        again.startup();
        let s = again.get_state();
        assert_eq!((s["state"].as_str(), s["available"]["version"].as_str()), (Some("ready"), Some("0.7.0")));

        // The machine restarts into 0.7.0: installed, no longer pending.
        fs::write(r.root.path().join("proc/cmdline"), "root=PARTLABEL=pyxis_0.7.0 ro\n").unwrap();
        let booted = UpdateService::new(Paths::with_root(r.root.path()), r.fake.clone(), Arc::new(|_, _| {}));
        booted.startup();
        let s = booted.get_state();
        assert_eq!(s["current"]["version"], "0.7.0");
        assert_eq!(s["state"], "idle");
        let h = booted.get_history();
        assert_eq!((h["entries"][0]["version"].as_str(), h["entries"][0]["result"].as_str()), (Some("0.7.0"), Some("installed")));
        assert!(!r.root.path().join("var/lib/pyxis/update/pending.json").exists());
        // A third start doesn't add it twice.
        booted.startup();
        assert_eq!(booted.get_history()["entries"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn a_bad_newer_entry_is_a_rollback_with_the_health_files_reason() {
        let r = rig_with("0.6.0", |p| {
            fs::write(p.join("efi/EFI/Linux/pyxis_0.7.0+0-3.efi"), b"uki").unwrap();
            let health = p.join("var/lib/pyxis/update/health");
            fs::create_dir_all(&health).unwrap();
            fs::write(
                health.join("0.7.0.json"),
                r#"{"version":"0.7.0","at":1767000000000,"failed":["shell","evo"],"detail":"no first paint in 120 s"}"#,
            )
            .unwrap();
        });
        r.service.startup();
        let s = r.service.get_state();
        assert_eq!(s["state"], "idle");
        assert_eq!(s["available"], Value::Null);
        let rb = &s["rolledBack"];
        assert_eq!((rb["from"].as_str(), rb["to"].as_str(), rb["at"].as_i64()), (Some("0.7.0"), Some("0.6.0"), Some(1767000000000)));
        assert_eq!(rb["reason"], "health check failed: shell, evo (no first paint in 120 s)");
        assert_eq!(names(&r), vec![SIGNAL_UPDATE_ROLLED_BACK]);
        assert_eq!(r.signals.lock()[0].1["from"], "0.7.0");
        let h = r.service.get_history();
        assert_eq!(h["entries"][0]["result"], "rolled-back");
        // Another start still reports it but doesn't repeat the signal or the entry.
        r.service.startup();
        assert_eq!(names(&r).len(), 1);
        assert_eq!(r.service.get_history()["entries"].as_array().unwrap().len(), 1);
        assert!(r.service.get_state()["rolledBack"].is_object());
    }

    #[test]
    fn a_rollback_without_a_health_file_still_says_something() {
        let r = rig_with("0.6.0", |p| {
            fs::write(p.join("efi/EFI/Linux/pyxis_0.7.0+0-2.efi"), b"uki").unwrap();
        });
        r.service.startup();
        let rb = r.service.get_state()["rolledBack"].clone();
        assert_eq!(rb["from"], "0.7.0");
        assert!(rb["reason"].as_str().unwrap().contains("did not finish starting"));
        assert!(rb["at"].as_i64().unwrap() > 0);
    }

    #[test]
    fn a_bad_older_entry_is_not_a_rollback() {
        let r = rig_with("0.7.0", |p| {
            fs::write(p.join("efi/EFI/Linux/pyxis_0.6.0+0-3.efi"), b"uki").unwrap();
        });
        r.service.startup();
        assert_eq!(r.service.get_state()["rolledBack"], Value::Null);
    }

    #[test]
    fn a_newer_entry_with_tries_left_is_ready_not_a_rollback() {
        let r = rig_with("0.6.0", |p| {
            fs::write(p.join("efi/EFI/Linux/pyxis_0.7.0+2-1.efi"), b"uki").unwrap();
        });
        r.service.startup();
        let s = r.service.get_state();
        assert_eq!((s["state"].as_str(), s["rolledBack"].clone()), (Some("ready"), Value::Null));
    }

    #[test]
    fn history_is_newest_first_and_capped() {
        let r = rig("0.6.0");
        for i in 0..(HISTORY_MAX + 5) {
            r.service.record(&format!("0.7.{i}"), "failed", None);
        }
        let h = r.service.get_history();
        let entries = h["entries"].as_array().unwrap();
        assert_eq!(entries.len(), HISTORY_MAX);
        assert_eq!(entries[0]["version"], format!("0.7.{}", HISTORY_MAX + 4));
    }

    #[test]
    fn a_metered_link_skips_the_daily_check_but_not_a_manual_one() {
        let r = rig("0.6.0");
        *r.fake.metered.lock() = true;
        r.service.automatic_check();
        assert_eq!(r.fake.checks.load(AtomicOrdering::SeqCst), 0);
        r.service.check().unwrap();
        assert_eq!(r.fake.checks.load(AtomicOrdering::SeqCst), 1);
        *r.fake.metered.lock() = false;
        r.service.automatic_check();
        assert_eq!(r.fake.checks.load(AtomicOrdering::SeqCst), 2);
    }

    #[test]
    fn the_user_is_told_once_about_an_update_they_did_not_look_for() {
        let r = rig("0.6.0");
        assert_eq!(r.service.automatic_check(), None);
        *r.fake.newest.lock() = Some("0.7.0".into());
        assert_eq!(r.service.automatic_check().as_deref(), Some("0.7.0"));
        assert_eq!(r.service.automatic_check(), None);
        *r.fake.newest.lock() = Some("0.8.0".into());
        r.service.check().unwrap();
        assert_eq!(r.service.automatic_check(), None);
    }

    #[test]
    fn a_found_update_is_still_there_after_a_restart_until_it_runs() {
        let r = rig("0.6.0");
        *r.fake.newest.lock() = Some("0.7.0".into());
        r.service.check().unwrap();
        let start = |r: &Rig| {
            let again = UpdateService::new(Paths::with_root(r.root.path()), r.fake.clone(), Arc::new(|_, _| {}));
            again.startup();
            again.get_state()
        };
        assert_eq!(start(&r)["available"]["version"], "0.7.0");
        fs::write(r.root.path().join("proc/cmdline"), "quiet root=PARTLABEL=pyxis_0.7.0 ro\n").unwrap();
        assert_eq!(start(&r)["available"], Value::Null);
    }

    #[test]
    fn a_failed_daily_check_leaves_no_error_up() {
        let r = rig("0.6.0");
        *r.fake.check_error.lock() = Some("offline".into());
        r.service.automatic_check();
        let s = r.service.get_state();
        assert_eq!((s["state"].as_str(), s["error"].clone()), (Some("idle"), Value::Null));
    }

    #[test]
    fn the_next_check_is_due_a_day_after_the_last() {
        let r = rig("0.6.0");
        assert_eq!(r.service.seconds_until_due(), 0);
        r.service.check().unwrap();
        let due = r.service.seconds_until_due();
        assert!(due > 86_000 && due <= 86_400, "{due}");
        // It is remembered across a restart.
        let again = UpdateService::new(Paths::with_root(r.root.path()), r.fake.clone(), Arc::new(|_, _| {}));
        assert!(again.seconds_until_due() > 86_000);
    }

    fn etc_rig(first: &[(&str, &str)], upper: &[(&str, &str)]) -> Rig {
        rig_with("0.6.0", |p| {
            let lower = p.join("run/pyxis/etc-lower");
            for (name, body) in first {
                let f = lower.join(name);
                fs::create_dir_all(f.parent().unwrap()).unwrap();
                fs::write(f, body).unwrap();
            }
            let up = p.join("var/lib/pyxis/etc/upper");
            for (name, body) in upper {
                let f = up.join(name);
                fs::create_dir_all(f.parent().unwrap()).unwrap();
                fs::write(f, body).unwrap();
            }
        })
    }

    #[test]
    fn etc_files_the_new_image_changed_under_the_overlay_are_listed() {
        let r = etc_rig(
            &[("hostname", "pyxis"), ("ssh/sshd_config", "v1"), ("motd", "hello")],
            &[("hostname", "mine"), ("ssh/sshd_config", "tuned")],
        );
        r.service.startup(); // 0.6.0 first boot: a baseline, nothing listed
        assert_eq!(r.service.get_state()["etcShadowed"], json!([]));

        // 0.7.0 boots: the image changed sshd_config and motd; the user's overlay
        // holds hostname (unchanged in the image) and sshd_config.
        let lower = r.root.path().join("run/pyxis/etc-lower");
        fs::write(lower.join("ssh/sshd_config"), "v2").unwrap();
        fs::write(lower.join("motd"), "hello again").unwrap();
        fs::write(r.root.path().join("proc/cmdline"), "root=PARTLABEL=pyxis_0.7.0 ro\n").unwrap();
        let next = UpdateService::new(Paths::with_root(r.root.path()), r.fake.clone(), Arc::new(|_, _| {}));
        next.startup();
        assert_eq!(next.get_state()["etcShadowed"], json!(["/etc/ssh/sshd_config"]));

        // Same version, started again: remembered; reverting the file clears it.
        let again = UpdateService::new(Paths::with_root(r.root.path()), r.fake.clone(), Arc::new(|_, _| {}));
        again.startup();
        assert_eq!(again.get_state()["etcShadowed"], json!(["/etc/ssh/sshd_config"]));
        fs::remove_file(r.root.path().join("var/lib/pyxis/etc/upper/ssh/sshd_config")).unwrap();
        again.startup();
        assert_eq!(again.get_state()["etcShadowed"], json!([]));
    }

    #[test]
    fn no_lower_layer_means_nothing_to_list() {
        let r = rig("0.6.0");
        r.service.startup();
        assert_eq!(r.service.get_state()["etcShadowed"], json!([]));
    }
}
