//! Installer and first-boot setup: `org.pyxis.setup` (Alpha 7 wave 2, plan §5.2).
//!
//! Two jobs, one capability (`system:setup`, held only by the image app
//! `org.pyxis.setup`):
//!
//! * **live** (`pyxis.live=1` on the command line): partition a disk and write
//!   the signed system from the install medium to it ([`SetupService::install`]);
//! * **first boot** (an installed system with no `/var/lib/pyxis/session-user`
//!   and not a dev image): create the first account on the running system
//!   ([`SetupService::create_account`]).
//!
//! Nothing here asks for a password: the live session's user has none. The
//! gates are the mode and, for `install`, the disk's model typed back
//! (`confirm`), which the page asks the user for. A page never sees a device
//! path: disks are named by [`disk_id`], 16 hex digits of sha256 of the disk's
//! `/dev/disk/by-id` name.
//!
//! Everything that touches a disk, a mount or the target root sits behind
//! [`SetupRunner`] (the real one runs lsblk, wipefs, sfdisk, mkfs, xz, dd,
//! bootctl, gpgv and mount), so the tests run on a fake that records each call
//! and can fail any of them. File writes (the account lines, the UKIs, the
//! locale files) are plain `std::fs` under the directories [`Paths`] names, so
//! tests point them at a temp dir. `PYXIS_SETUP_ROOT` moves what the service
//! *reads* (`proc/cmdline`, `etc/`, `usr/share/X11/xkb`, `var/lib/pyxis/`, the
//! pubring) and its work directory (`PYXIS_SETUP_WORK`, default
//! `<root>/run/pyxis/setup`, where the medium, the new ESP and the new data
//! partition are mounted).
//!
//! # Calls this makes outside Echo (contract with the other lanes)
//!
//! * `/usr/libexec/pyxis/data-luks format DEV` and `data-luks open DEV`
//!   (lane `luks`), the passphrase on **stdin**, its exact bytes with no
//!   trailing newline, never argv. `open` must leave `/dev/mapper/pyxis-data`.
//!   The mapping is closed again with `cryptsetup close pyxis-data`.
//! * The medium: `/dev/disk/by-label/PYXIS_*`, channel directory `pyxis/` with
//!   `SHA256SUMS`, `SHA256SUMS.gpg`, `pyxis_<ver>.root.raw.xz` and
//!   `pyxis_<ver>.efi` (lane `iso`); the recovery UKI is looked for at
//!   [`RECOVERY_CANDIDATES`] on it.
//! * `gpgv --keyring /usr/lib/systemd/import-pubring.gpg` (the same ring
//!   sysupdate uses).
//! * [`BOARD`], only in the image of a machine that isn't a PC (a tablet whose
//!   disk also holds what starts it, and that starts through GRUB with a
//!   description of its parts). It makes the partitions and writes the start
//!   files in place of steps 2 and 5: `BOARD partition DISK VERSION` prints the
//!   ESP, the system's and the data's partition on one line, and
//!   `BOARD start ESP ROOT FILES` gets `pyxis_<ver>.boot.tar`, which such a
//!   medium has (and signs) in place of the UKI.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use anyhow::{anyhow, bail, Context, Result};
use parking_lot::Mutex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tracing::{info, warn};

use super::session::hash_password_yescrypt;
use super::time::{is_zone_name, TimeService};

pub const SETUP_IFACE: &str = "org.pyxis.setup";
pub const SIGNAL_SETUP_PROGRESS: &str = "SetupProgress";
pub const SIGNAL_SETUP_FINISHED: &str = "SetupFinished";

/// Disks under this are listed but can't be installed to (§5.2).
pub const MIN_DISK_BYTES: u64 = 16 * 1024 * 1024 * 1024;
/// Where the helper of lane `luks` lives.
pub const DATA_LUKS: &str = "/usr/libexec/pyxis/data-luks";
/// The mapping `data-luks open` makes.
pub const DATA_MAPPING: &str = "/dev/mapper/pyxis-data";
/// What a boot-tries UKI starts with: the same three as the update service.
const UKI_TRIES: u32 = 3;
/// See the module's notes. Relative to the root.
const BOARD: &str = "usr/libexec/pyxis/setup-board";
/// Groups the first user joins.
pub const USER_GROUPS: [&str; 4] = ["video", "render", "audio", "input"];
/// Where the recovery UKI may be on the medium, in order.
pub const RECOVERY_CANDIDATES: [&str; 4] =
    ["EFI/pyxis/pyxis-recovery.efi", "EFI/Linux/pyxis-recovery.efi", "pyxis/pyxis-recovery.efi", "pyxis-recovery.efi"];
/// What the new ESP's `loader.conf` says (no menu unless a key is
/// held while the machine starts). No `default`: systemd-boot then takes the newest entry that
/// still has tries, and Recovery when none does; a named default is started even without tries.
const LOADER_CONF: &str = "timeout 0\n";
/// libxcrypt refuses a passphrase of 512 bytes with its NUL.
const PASSWORD_MAX_BYTES: usize = 511;

const ESP_TYPE: &str = "C12A7328-F81F-11D2-BA4B-00A0C93EC93B";
const ROOT_TYPE: &str = "4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709";
const DATA_TYPE: &str = "0FC63DAF-8483-4772-8E79-3D69D8477DE4";

type Notifier = Arc<dyn Fn(&'static str, Value) + Send + Sync>;

// ---------------------------------------------------------------------------
// The runner: everything that touches the system.
// ---------------------------------------------------------------------------

pub trait SetupRunner: Send + Sync {
    /// Run a program and return its stdout (lsblk, locale).
    fn output(&self, program: &str, args: &[&str]) -> Result<String>;
    /// Run a program to completion; `stdin` is fed to it (a passphrase, an
    /// sfdisk script). An error carries the program's own complaint.
    fn run(&self, program: &str, args: &[&str], stdin: Option<&[u8]>) -> Result<()>;
    /// `/dev/disk/by-id` names per disk node (`/dev/sda` -> names).
    fn disk_ids(&self) -> Result<BTreeMap<String, Vec<String>>>;
    /// The device holding the install medium (`/dev/disk/by-label/PYXIS_*`).
    fn find_medium(&self) -> Result<Option<String>>;
    /// `xz -dc IMAGE | dd of=DEV`; `progress` gets 0..1.
    fn write_image(&self, image: &Path, dev: &str, progress: &mut dyn FnMut(f64)) -> Result<()>;
}

/// The real thing.
pub struct CommandRunner;

impl CommandRunner {
    fn describe(program: &str, args: &[&str]) -> String {
        format!("{program} {}", args.join(" "))
    }
}

impl SetupRunner for CommandRunner {
    fn output(&self, program: &str, args: &[&str]) -> Result<String> {
        let out = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("running {program}"))?;
        if !out.status.success() {
            bail!(
                "{} failed ({}): {}",
                Self::describe(program, args),
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn run(&self, program: &str, args: &[&str], stdin: Option<&[u8]>) -> Result<()> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("running {program}"))?;
        if let (Some(bytes), Some(mut pipe)) = (stdin, child.stdin.take()) {
            // A program that exits early closes the pipe: its status says why.
            let _ = pipe.write_all(bytes);
        }
        let out = child.wait_with_output().with_context(|| format!("waiting for {program}"))?;
        if !out.status.success() {
            bail!(
                "{} failed ({}): {}",
                Self::describe(program, args),
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(())
    }

    fn disk_ids(&self) -> Result<BTreeMap<String, Vec<String>>> {
        let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let Ok(dir) = fs::read_dir("/dev/disk/by-id") else {
            return Ok(map);
        };
        for entry in dir.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.contains("-part") {
                continue;
            }
            if let Ok(target) = fs::canonicalize(entry.path()) {
                map.entry(target.to_string_lossy().into_owned()).or_default().push(name);
            }
        }
        Ok(map)
    }

    fn find_medium(&self) -> Result<Option<String>> {
        let Ok(dir) = fs::read_dir("/dev/disk/by-label") else {
            return Ok(None);
        };
        let mut found: Vec<PathBuf> = dir
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("PYXIS_"))
            .map(|e| e.path())
            .collect();
        found.sort();
        Ok(found
            .into_iter()
            .find_map(|p| fs::canonicalize(p).ok())
            .map(|p| p.to_string_lossy().into_owned()))
    }

    fn write_image(&self, image: &Path, dev: &str, progress: &mut dyn FnMut(f64)) -> Result<()> {
        let total = fs::metadata(image).map(|m| m.len()).unwrap_or(0).max(1);
        let mut xz = Command::new("xz")
            .arg("-dc")
            .arg(image)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("running xz")?;
        let xz_out = xz.stdout.take().ok_or_else(|| anyhow!("no xz output"))?;
        let mut dd = Command::new("dd")
            .arg(format!("of={dev}"))
            .args(["bs=4M", "conv=fsync", "iflag=fullblock"])
            .stdin(Stdio::from(xz_out))
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .context("running dd")?;
        // Progress: how far xz has read of the compressed file, from its
        // descriptor's offset. Best effort; 0 when /proc says nothing.
        let xz_pid = xz.id();
        let image_path = fs::canonicalize(image).unwrap_or_else(|_| image.to_path_buf());
        let mut last = -1.0;
        loop {
            match dd.try_wait().context("waiting for dd")? {
                Some(_) => break,
                None => {
                    if let Some(pos) = input_offset(xz_pid, &image_path) {
                        let p = (pos as f64 / total as f64).clamp(0.0, 1.0);
                        if p - last >= 0.005 {
                            progress(p);
                            last = p;
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(500));
                }
            }
        }
        let dd_out = dd.wait_with_output().context("waiting for dd")?;
        let mut xz_err = String::new();
        if let Some(mut e) = xz.stderr.take() {
            let _ = e.read_to_string(&mut xz_err);
        }
        let xz_status = xz.wait().context("waiting for xz")?;
        if !xz_status.success() {
            bail!("xz -dc {} failed ({xz_status}): {}", image.display(), xz_err.trim());
        }
        if !dd_out.status.success() {
            bail!("dd of={dev} failed ({}): {}", dd_out.status, String::from_utf8_lossy(&dd_out.stderr).trim());
        }
        progress(1.0);
        Ok(())
    }
}

/// The read offset of `pid`'s open descriptor on `file`, from `/proc`.
fn input_offset(pid: u32, file: &Path) -> Option<u64> {
    for fd in fs::read_dir(format!("/proc/{pid}/fd")).ok()?.flatten() {
        if fs::read_link(fd.path()).ok().as_deref() == Some(file) {
            let info = fs::read_to_string(format!("/proc/{pid}/fdinfo/{}", fd.file_name().to_string_lossy())).ok()?;
            return info.lines().find_map(|l| l.strip_prefix("pos:")).and_then(|v| v.trim().parse().ok());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Paths and modes
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Paths {
    pub root: PathBuf,
    /// Where the medium, the new ESP, the new data partition and a bind of the
    /// live root are mounted during an install.
    pub work: PathBuf,
}

impl Paths {
    pub fn system() -> Self {
        let root: PathBuf = std::env::var_os("PYXIS_SETUP_ROOT").map(PathBuf::from).unwrap_or_else(|| "/".into());
        let work = std::env::var_os("PYXIS_SETUP_WORK")
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("run/pyxis/setup"));
        Self { root, work }
    }

    pub fn with_root(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let work = root.join("run/pyxis/setup");
        Self { root, work }
    }

    fn cmdline(&self) -> PathBuf {
        self.root.join("proc/cmdline")
    }
    fn session_user_file(&self) -> PathBuf {
        self.root.join("var/lib/pyxis/session-user")
    }
    fn dev_marker(&self) -> PathBuf {
        self.root.join("etc/pyxis/dev-image")
    }
    fn pubring(&self) -> PathBuf {
        self.root.join("usr/lib/systemd/import-pubring.gpg")
    }
    fn evdev_lst(&self) -> PathBuf {
        self.root.join("usr/share/X11/xkb/rules/evdev.lst")
    }
    /// The image's own `/etc`: the overlay's lower layer when there is one
    /// (the initrd bind-mounts it), else `/etc`.
    fn etc_source(&self) -> PathBuf {
        let lower = self.root.join("run/pyxis/etc-lower");
        if lower.join("passwd").is_file() {
            lower
        } else {
            self.root.join("etc")
        }
    }
    fn etc(&self) -> PathBuf {
        self.root.join("etc")
    }
    /// This machine's own program for the disk and the start files, if it has one.
    fn board(&self) -> Option<String> {
        let p = self.root.join(BOARD);
        p.is_file().then(|| p.to_string_lossy().into_owned())
    }
    fn medium_mount(&self) -> PathBuf {
        self.work.join("medium")
    }
    fn esp_mount(&self) -> PathBuf {
        self.work.join("esp")
    }
    fn data_mount(&self) -> PathBuf {
        self.work.join("target")
    }
    fn live_root_mount(&self) -> PathBuf {
        self.work.join("live-root")
    }
    /// The overlay's upper layer inside a mounted data partition. The data
    /// partition is the installed system's `/var`, so its root is `/var`.
    fn etc_upper_in(target: &Path) -> PathBuf {
        target.join("lib/pyxis/etc/upper")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Live,
    FirstBoot,
    Installed,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Live => "live",
            Mode::FirstBoot => "first-boot",
            Mode::Installed => "installed",
        }
    }
}

/// 16 hex digits of sha256 of a `/dev/disk/by-id` name.
pub fn disk_id(by_id_name: &str) -> String {
    let digest = Sha256::digest(by_id_name.as_bytes());
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut f = fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).with_context(|| format!("reading {}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

// ---------------------------------------------------------------------------
// Disks
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    pub id: String,
    /// `/dev/sda`. Never leaves Echo.
    pub path: String,
    pub model: String,
    pub vendor: String,
    pub size_bytes: u64,
    pub removable: bool,
    pub boot_medium: bool,
    pub transport: String,
    pub too_small: bool,
}

impl Disk {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "model": self.model,
            "vendor": self.vendor,
            "sizeBytes": self.size_bytes,
            "removable": self.removable,
            "bootMedium": self.boot_medium,
            "transport": self.transport,
            "tooSmall": self.too_small,
        })
    }
}

const NO_MODEL: &str = "Unnamed disk";
/// Mount points that say "this disk holds the running system or the medium".
const BOOT_MOUNTS: [&str; 3] = ["/", "/run/pyxis/medium", "/run/initramfs/live"];

fn jstr(v: &Value, key: &str) -> String {
    v.get(key).and_then(|x| x.as_str()).map(|s| s.trim().to_string()).unwrap_or_default()
}

/// lsblk prints booleans as `true` or as `"1"` depending on its version.
fn jbool(v: &Value, key: &str) -> bool {
    match v.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => s == "1" || s == "true",
        Some(Value::Number(n)) => n.as_u64() == Some(1),
        _ => false,
    }
}

fn jsize(v: &Value, key: &str) -> u64 {
    match v.get(key) {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

/// Whether this node or anything under it is the install medium (a label
/// `PYXIS_*`) or holds the running root.
fn holds_boot(node: &Value) -> bool {
    if jstr(node, "label").starts_with("PYXIS_") {
        return true;
    }
    let mut mounts: Vec<String> = Vec::new();
    match node.get("mountpoints") {
        Some(Value::Array(a)) => mounts.extend(a.iter().filter_map(|m| m.as_str().map(String::from))),
        _ => {
            let m = jstr(node, "mountpoint");
            if !m.is_empty() {
                mounts.push(m);
            }
        }
    }
    if mounts.iter().any(|m| BOOT_MOUNTS.contains(&m.as_str())) {
        return true;
    }
    node.get("children")
        .and_then(|c| c.as_array())
        .map(|c| c.iter().any(holds_boot))
        .unwrap_or(false)
}

fn is_skipped_name(name: &str) -> bool {
    ["loop", "sr", "zram", "ram", "fd", "dm-", "md", "nbd"].iter().any(|p| name.starts_with(p))
}

/// The id of a disk: a `wwn-` by-id name if it has one, else the first by-id
/// name sorted; with no by-id names, lsblk's wwn or serial, else its place,
/// make and size (still stable across boots on one machine).
fn stable_name(node: &Value, by_id: &BTreeMap<String, Vec<String>>, path: &str) -> String {
    if let Some(names) = by_id.get(path) {
        let mut names: Vec<&String> = names.iter().collect();
        names.sort();
        if let Some(n) = names.iter().find(|n| n.starts_with("wwn-")).or(names.first()) {
            return (*n).clone();
        }
    }
    for key in ["wwn", "serial"] {
        let v = jstr(node, key);
        if !v.is_empty() {
            return format!("{key}-{v}");
        }
    }
    format!("{}-{}-{}", jstr(node, "vendor"), jstr(node, "model"), jsize(node, "size"))
}

pub fn parse_disks(lsblk: &str, by_id: &BTreeMap<String, Vec<String>>) -> Result<Vec<Disk>> {
    let doc: Value = serde_json::from_str(lsblk).context("lsblk printed something that isn't JSON")?;
    let devices = doc.get("blockdevices").and_then(|d| d.as_array()).ok_or_else(|| anyhow!("lsblk listed no blockdevices"))?;
    let mut disks = Vec::new();
    for node in devices {
        let name = jstr(node, "name");
        // A disk nobody can write to is no choice: a tablet's firmware, a locked card.
        // The medium stays listed, with the reason.
        if jstr(node, "type") != "disk" || is_skipped_name(&name) || (jbool(node, "ro") && !holds_boot(node)) {
            continue;
        }
        let path = {
            let p = jstr(node, "path");
            if p.is_empty() { format!("/dev/{name}") } else { p }
        };
        let size = jsize(node, "size");
        let model = {
            let m = jstr(node, "model");
            if m.is_empty() { NO_MODEL.to_string() } else { m }
        };
        disks.push(Disk {
            id: disk_id(&stable_name(node, by_id, &path)),
            path,
            model,
            vendor: jstr(node, "vendor"),
            size_bytes: size,
            removable: jbool(node, "rm"),
            boot_medium: holds_boot(node),
            transport: jstr(node, "tran"),
            too_small: size < MIN_DISK_BYTES,
        });
    }
    disks.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(disks)
}

/// The device node of partition `n` of `disk`: `sda` -> `sda2`, `nvme0n1` ->
/// `nvme0n1p2`.
pub fn partition_path(disk: &str, n: u32) -> String {
    if disk.chars().last().is_some_and(|c| c.is_ascii_digit()) {
        format!("{disk}p{n}")
    } else {
        format!("{disk}{n}")
    }
}

// ---------------------------------------------------------------------------
// Keyboards and languages
// ---------------------------------------------------------------------------

/// The `! layout` section of xkb's `evdev.lst`: `  us   English (US)`.
pub fn parse_layouts(evdev_lst: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut in_layouts = false;
    for line in evdev_lst.lines() {
        if let Some(section) = line.trim_start().strip_prefix('!') {
            in_layouts = section.trim() == "layout";
            continue;
        }
        if !in_layouts {
            continue;
        }
        let line = line.trim();
        if let Some((id, name)) = line.split_once(char::is_whitespace) {
            out.push((id.to_string(), name.trim().to_string()));
        }
    }
    out
}

fn language_name(code: &str) -> Option<&'static str> {
    Some(match code {
        "ar" => "Arabic", "bg" => "Bulgarian", "ca" => "Catalan", "cs" => "Czech",
        "da" => "Danish", "de" => "German", "el" => "Greek", "en" => "English",
        "es" => "Spanish", "et" => "Estonian", "fi" => "Finnish", "fr" => "French",
        "he" => "Hebrew", "hi" => "Hindi", "hr" => "Croatian", "hu" => "Hungarian",
        "id" => "Indonesian", "it" => "Italian", "ja" => "Japanese", "ko" => "Korean",
        "lt" => "Lithuanian", "lv" => "Latvian", "nb" => "Norwegian Bokmal", "nl" => "Dutch",
        "pl" => "Polish", "pt" => "Portuguese", "ro" => "Romanian", "ru" => "Russian",
        "sk" => "Slovak", "sl" => "Slovenian", "sr" => "Serbian", "sv" => "Swedish",
        "th" => "Thai", "tr" => "Turkish", "uk" => "Ukrainian", "vi" => "Vietnamese",
        "zh" => "Chinese",
        _ => return None,
    })
}

fn region_name(code: &str) -> Option<&'static str> {
    Some(match code {
        "US" => "US", "GB" => "UK", "CA" => "Canada", "AU" => "Australia", "NZ" => "New Zealand",
        "IE" => "Ireland", "IN" => "India", "ZA" => "South Africa", "DE" => "Germany",
        "AT" => "Austria", "CH" => "Switzerland", "FR" => "France", "BE" => "Belgium",
        "ES" => "Spain", "MX" => "Mexico", "AR" => "Argentina", "PT" => "Portugal",
        "BR" => "Brazil", "IT" => "Italy", "NL" => "Netherlands", "SE" => "Sweden",
        "NO" => "Norway", "DK" => "Denmark", "FI" => "Finland", "PL" => "Poland",
        "RU" => "Russia", "UA" => "Ukraine", "JP" => "Japan", "KR" => "Korea",
        "CN" => "China", "TW" => "Taiwan", "TR" => "Turkey", "IL" => "Israel",
        _ => return None,
    })
}

/// `locale -a` lines to `{id, name}`: UTF-8 locales of the form `ll_CC`
/// only, `en_US.utf8` -> id `en_US.UTF-8`, name `English (US)`.
pub fn parse_languages(locale_a: &str) -> Vec<(String, String)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for line in locale_a.lines() {
        let line = line.trim();
        let Some((base, enc)) = line.split_once('.') else { continue };
        if !enc.eq_ignore_ascii_case("utf8") && !enc.eq_ignore_ascii_case("utf-8") {
            continue;
        }
        let Some((lang, region)) = base.split_once('_') else { continue };
        let region = region.split('@').next().unwrap_or(region);
        if lang.len() < 2 || lang.len() > 3 || region.len() != 2 || !lang.chars().all(|c| c.is_ascii_lowercase()) {
            continue;
        }
        let id = format!("{lang}_{region}.UTF-8");
        if !seen.insert(id.clone()) {
            continue;
        }
        let name = format!(
            "{} ({})",
            language_name(lang).unwrap_or(lang),
            region_name(region).unwrap_or(region)
        );
        out.push((id, name));
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

// ---------------------------------------------------------------------------
// Accounts and the files an install writes
// ---------------------------------------------------------------------------

/// Names an account may not take whatever the files say.
const RESERVED_NAMES: [&str; 5] = ["root", "nobody", "pyxisapp", "geckouser", "daemon"];

pub fn valid_user_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 32
        && (bytes[0].is_ascii_lowercase() || bytes[0] == b'_')
        && bytes[1..].iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

#[derive(Debug, Clone)]
struct Account {
    name: String,
    full_name: String,
    hash: String,
}

/// Everything the page said about the account, checked.
struct AccountInput {
    name: String,
    full_name: String,
    password: String,
}

fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(|x| x.as_str())
}

fn parse_account(body: &Value) -> Result<AccountInput> {
    let acct = body.get("account").ok_or_else(|| anyhow!("needs an `account`"))?;
    let name = str_of(acct, "name").unwrap_or("").to_string();
    if !valid_user_name(&name) {
        bail!("{name:?} is not a valid user name: use lowercase letters, digits, - and _, starting with a letter");
    }
    let password = str_of(acct, "password").unwrap_or("").to_string();
    if password.is_empty() {
        bail!("the account needs a password");
    }
    if password.len() > PASSWORD_MAX_BYTES {
        bail!("the password is too long (at most {PASSWORD_MAX_BYTES} bytes)");
    }
    if password.contains(['\n', '\r', '\0']) {
        bail!("the password can't contain a line break or NUL");
    }
    let full_name: String = str_of(acct, "fullName")
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control() && *c != ':')
        .take(64)
        .collect::<String>()
        .trim()
        .to_string();
    let full_name = if full_name.is_empty() { name.clone() } else { full_name };
    Ok(AccountInput { name, full_name, password })
}

fn read_or_empty(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn first_field_set(text: &str) -> BTreeSet<String> {
    text.lines().filter_map(|l| l.split(':').next()).map(String::from).collect()
}

fn id_set(text: &str, column: usize) -> BTreeSet<u32> {
    text.lines().filter_map(|l| l.split(':').nth(column)?.parse().ok()).collect()
}

/// The first uid from 1002 free in both passwd and group (never 1000/1001,
/// never the app uids from 10000 up).
fn first_free_uid(passwd: &str, group: &str) -> Result<u32> {
    let used: BTreeSet<u32> = id_set(passwd, 2).into_iter().chain(id_set(passwd, 3)).chain(id_set(group, 2)).collect();
    (1002..10000).find(|u| !used.contains(u)).ok_or_else(|| anyhow!("no free user id left"))
}

/// Add `user` to the member list (column `col`) of each group in `groups` the
/// file has, leaving every other line as it was.
fn add_to_groups(text: &str, groups: &[&str], user: &str, col: usize) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let mut fields: Vec<String> = line.split(':').map(String::from).collect();
        if fields.len() > col && groups.contains(&fields[0].as_str()) {
            let mut members: Vec<&str> = fields[col].split(',').filter(|m| !m.is_empty()).collect();
            if !members.contains(&user) {
                members.push(user);
            }
            fields[col] = members.join(",");
            out.push_str(&fields.join(":"));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

fn ensure_newline(mut s: String) -> String {
    if !s.is_empty() && !s.ends_with('\n') {
        s.push('\n');
    }
    s
}

/// Write `bytes` to `path` through a temporary name, so a reader sees the old
/// file or the new one.
fn write_atomic(path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    let dir = path.parent().ok_or_else(|| anyhow!("{} has no directory", path.display()))?;
    fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let tmp = dir.join(format!(".{}.setup-{}", path.file_name().unwrap_or_default().to_string_lossy(), std::process::id()));
    let _ = fs::remove_file(&tmp);
    {
        let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::set_permissions(&tmp, fs::Permissions::from_mode(mode))?;
    fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))
}

fn symlink_atomic(target: &str, link: &Path) -> Result<()> {
    let dir = link.parent().ok_or_else(|| anyhow!("{} has no directory", link.display()))?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{}.setup-{}", link.file_name().unwrap_or_default().to_string_lossy(), std::process::id()));
    let _ = fs::remove_file(&tmp);
    std::os::unix::fs::symlink(target, &tmp)?;
    fs::rename(&tmp, link).with_context(|| format!("replacing {}", link.display()))
}

/// Append the new user to `passwd`, `group`, `shadow` and `gshadow` read from
/// `src` and write the four to `dest` (the overlay's upper layer, or `/etc`
/// itself at first boot). Returns the uid.
fn write_account_files(src: &Path, dest: &Path, acct: &Account) -> Result<u32> {
    let passwd = read_or_empty(&src.join("passwd"));
    if passwd.is_empty() {
        bail!("{} has no passwd", src.display());
    }
    let group = read_or_empty(&src.join("group"));
    let shadow = read_or_empty(&src.join("shadow"));
    let gshadow = read_or_empty(&src.join("gshadow"));

    let names = first_field_set(&passwd);
    let group_names = first_field_set(&group);
    if names.contains(&acct.name) || group_names.contains(&acct.name) || RESERVED_NAMES.contains(&acct.name.as_str()) {
        bail!("the name {:?} is already taken", acct.name);
    }
    let uid = first_free_uid(&passwd, &group)?;
    let days = chrono::Utc::now().timestamp() / 86400;

    let passwd = ensure_newline(passwd)
        + &format!("{n}:x:{uid}:{uid}:{g}:/home/{n}:/bin/bash\n", n = acct.name, g = acct.full_name);
    let group = add_to_groups(&ensure_newline(group), &USER_GROUPS, &acct.name, 3) + &format!("{}:x:{uid}:\n", acct.name);
    let shadow = ensure_newline(shadow) + &format!("{}:{}:{days}:0:99999:7:::\n", acct.name, acct.hash);
    let gshadow = add_to_groups(&ensure_newline(gshadow), &USER_GROUPS, &acct.name, 3) + &format!("{}:!::\n", acct.name);

    write_atomic(&dest.join("passwd"), passwd.as_bytes(), 0o644)?;
    write_atomic(&dest.join("group"), group.as_bytes(), 0o644)?;
    write_atomic(&dest.join("shadow"), shadow.as_bytes(), 0o640)?;
    write_atomic(&dest.join("gshadow"), gshadow.as_bytes(), 0o640)?;
    if rustix::process::geteuid().is_root() {
        // shadow and gshadow belong to root:shadow.
        let shadow_gid = group.lines().find_map(|l| {
            let f: Vec<&str> = l.split(':').collect();
            (f.first() == Some(&"shadow")).then(|| f.get(2)?.parse::<u32>().ok()).flatten()
        });
        for f in ["shadow", "gshadow"] {
            let _ = std::os::unix::fs::chown(dest.join(f), Some(0), shadow_gid);
        }
    }
    Ok(uid)
}

/// `KEY=value` lines of `src`, with `key` set to `value`, written to `dest`.
fn set_key_value(src: &Path, dest: &Path, key: &str, value: &str) -> Result<()> {
    let mut text: String = read_or_empty(src)
        .lines()
        .filter(|l| !l.trim_start().starts_with(&format!("{key}=")))
        .map(|l| format!("{l}\n"))
        .collect();
    text.push_str(&format!("{key}={value}\n"));
    write_atomic(dest, text.as_bytes(), 0o644)
}

/// `localtime`, `timezone`, `default/keyboard` and `locale.conf`.
///
/// The layout goes in `default/keyboard`, not `vconsole.conf`: Debian's
/// `tmpfiles.d/debian.conf` has `L+ /etc/vconsole.conf - - - - default/keyboard`,
/// which replaces any `vconsole.conf` with that link at every boot.
fn write_locale_files(src: &Path, dest: &Path, timezone: &str, keyboard: &str, language: &str) -> Result<()> {
    symlink_atomic(&format!("/usr/share/zoneinfo/{timezone}"), &dest.join("localtime"))?;
    write_atomic(&dest.join("timezone"), format!("{timezone}\n").as_bytes(), 0o644)?;
    set_key_value(&src.join("default/keyboard"), &dest.join("default/keyboard"), "XKBLAYOUT", keyboard)?;
    set_key_value(&src.join("locale.conf"), &dest.join("locale.conf"), "LANG", language)?;
    Ok(())
}

/// A home directory 0700 owned by the new user (the chown only as root).
fn make_home(home: &Path, uid: u32) -> Result<()> {
    fs::create_dir_all(home).with_context(|| format!("creating {}", home.display()))?;
    fs::set_permissions(home, fs::Permissions::from_mode(0o700))?;
    if rustix::process::geteuid().is_root() {
        std::os::unix::fs::chown(home, Some(uid), Some(uid)).with_context(|| format!("giving {} to uid {uid}", home.display()))?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The service
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Checking,
    Partitioning,
    Encrypting,
    Writing,
    Bootloader,
    Account,
    Finishing,
}

impl Step {
    fn as_str(self) -> &'static str {
        match self {
            Step::Checking => "checking",
            Step::Partitioning => "partitioning",
            Step::Encrypting => "encrypting",
            Step::Writing => "writing",
            Step::Bootloader => "bootloader",
            Step::Account => "account",
            Step::Finishing => "finishing",
        }
    }

    /// Where the step starts and ends on the overall 0..1 bar.
    fn span(self) -> (f64, f64) {
        match self {
            Step::Checking => (0.0, 0.05),
            Step::Partitioning => (0.05, 0.10),
            Step::Encrypting => (0.10, 0.15),
            Step::Writing => (0.15, 0.80),
            Step::Bootloader => (0.80, 0.88),
            Step::Account => (0.88, 0.96),
            Step::Finishing => (0.96, 1.0),
        }
    }

    /// What the user reads when this step fails.
    fn sentence(self) -> &'static str {
        match self {
            Step::Checking => "The install medium could not be read. Nothing was changed on your disk.",
            Step::Partitioning => "The disk could not be set up. Try another disk.",
            Step::Encrypting => "Encryption could not be set up. Nothing was installed.",
            Step::Writing => "The system could not be written to the disk. Try another disk.",
            Step::Bootloader => "The boot loader could not be installed. Try another disk.",
            Step::Account => "Your account could not be created on the new system.",
            Step::Finishing => "The installation could not be completed.",
        }
    }
}

/// A failed step: the sentence for the user, and what went wrong for the log.
struct StepError {
    step: Step,
    user: String,
    source: anyhow::Error,
}

fn at<T>(step: Step, r: Result<T>) -> std::result::Result<T, StepError> {
    r.map_err(|source| StepError { step, user: step.sentence().to_string(), source })
}

fn at_with<T>(step: Step, user: &str, r: Result<T>) -> std::result::Result<T, StepError> {
    r.map_err(|source| StepError { step, user: user.to_string(), source })
}

/// [`BOARD`]'s failures. It says in a few words why it stopped (an empty battery, say),
/// and there is no other disk to suggest.
fn board_step<T>(step: Step, r: Result<T>) -> std::result::Result<T, StepError> {
    r.map_err(|source| {
        let said = source.to_string();
        let why = match said.rsplit_once("): ") {
            Some((_, why)) if !why.is_empty() => format!(": {}", why.lines().last().unwrap_or(why)),
            _ => String::new(),
        };
        let user = format!("This tablet's storage could not be set up{why}. The logs on the install stick say more.");
        StepError { step, user, source }
    })
}

/// An accepted `install`, ready to run.
pub struct Plan {
    disk: Disk,
    account: Account,
    timezone: String,
    keyboard: String,
    language: String,
    passphrase: Option<String>,
}

/// What the medium offers.
struct Channel {
    version: String,
    root_xz: PathBuf,
    /// The UKI, or with a [`BOARD`] its start files.
    boot: PathBuf,
}

pub struct SetupService {
    paths: Paths,
    runner: Arc<dyn SetupRunner>,
    notify: Notifier,
    running: Mutex<bool>,
}

/// Clears the "an install is running" flag however the install ended.
struct RunningGuard<'a>(&'a SetupService);
impl Drop for RunningGuard<'_> {
    fn drop(&mut self) {
        *self.0.running.lock() = false;
    }
}

impl SetupService {
    pub fn system(notify: Notifier) -> Arc<Self> {
        Self::new(Paths::system(), Arc::new(CommandRunner), notify)
    }

    pub fn new(paths: Paths, runner: Arc<dyn SetupRunner>, notify: Notifier) -> Arc<Self> {
        Arc::new(Self { paths, runner, notify, running: Mutex::new(false) })
    }

    // -- modes ------------------------------------------------------------

    pub fn mode(&self) -> Mode {
        let live = read_or_empty(&self.paths.cmdline()).split_whitespace().any(|t| t == "pyxis.live=1");
        if live {
            Mode::Live
        } else if self.paths.session_user_file().exists() || self.paths.dev_marker().exists() {
            Mode::Installed
        } else {
            Mode::FirstBoot
        }
    }

    fn image_version(&self) -> String {
        for rel in ["usr/lib/os-release", "etc/os-release"] {
            let text = read_or_empty(&self.paths.root.join(rel));
            for key in ["IMAGE_VERSION", "VERSION_ID"] {
                if let Some(v) = text.lines().find_map(|l| l.strip_prefix(&format!("{key}="))) {
                    let v = v.trim().trim_matches('"');
                    if !v.is_empty() {
                        return v.to_string();
                    }
                }
            }
        }
        String::new()
    }

    pub fn get_mode(&self) -> Value {
        json!({"mode": self.mode().as_str(), "version": self.image_version()})
    }

    // -- listings ---------------------------------------------------------

    fn disks(&self) -> Result<Vec<Disk>> {
        let lsblk = self.runner.output(
            "lsblk",
            &["--json", "--bytes", "--output", "NAME,PATH,TYPE,SIZE,MODEL,VENDOR,RM,TRAN,LABEL,MOUNTPOINTS,SERIAL,WWN,RO"],
        )?;
        let ids = self.runner.disk_ids().unwrap_or_default();
        parse_disks(&lsblk, &ids)
    }

    pub fn list_disks(&self) -> Result<Value> {
        Ok(json!({"disks": self.disks()?.iter().map(Disk::to_json).collect::<Vec<_>>()}))
    }

    fn layouts(&self) -> Vec<(String, String)> {
        parse_layouts(&read_or_empty(&self.paths.evdev_lst()))
    }

    pub fn list_keyboards(&self) -> Result<Value> {
        let layouts = self.layouts();
        if layouts.is_empty() {
            bail!("this image has no keyboard layouts (usr/share/X11/xkb/rules/evdev.lst)");
        }
        Ok(json!({"layouts": layouts.iter().map(|(id, name)| json!({"id": id, "name": name})).collect::<Vec<_>>()}))
    }

    fn languages(&self) -> Result<Vec<(String, String)>> {
        Ok(parse_languages(&self.runner.output("locale", &["-a"])?))
    }

    pub fn list_languages(&self) -> Result<Value> {
        let langs = self.languages()?;
        Ok(json!({"languages": langs.iter().map(|(id, name)| json!({"id": id, "name": name})).collect::<Vec<_>>()}))
    }

    // -- validation shared by install and createAccount ---------------------

    /// Check timezone, keyboard and language against what the image has.
    fn check_locale(&self, body: &Value) -> Result<(String, String, String)> {
        let timezone = str_of(body, "timezone").ok_or_else(|| anyhow!("needs a `timezone`"))?.to_string();
        if !is_zone_name(&timezone) {
            bail!("{timezone:?} is not a time zone name");
        }
        if timezone != "UTC" {
            let zones = TimeService::with_root(&self.paths.root).list_timezones()?;
            if !zones.iter().any(|z| z.id == timezone) {
                bail!("unknown time zone {timezone:?} (not in zone1970.tab)");
            }
        }
        let keyboard = str_of(body, "keyboard").ok_or_else(|| anyhow!("needs a `keyboard`"))?.to_string();
        let layouts = self.layouts();
        let kb_ok = if layouts.is_empty() {
            !keyboard.is_empty() && keyboard.len() <= 16 && keyboard.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        } else {
            layouts.iter().any(|(id, _)| *id == keyboard)
        };
        if !kb_ok {
            bail!("unknown keyboard layout {keyboard:?}");
        }
        let language = str_of(body, "language").ok_or_else(|| anyhow!("needs a `language`"))?.to_string();
        if !self.languages()?.iter().any(|(id, _)| *id == language) {
            bail!("unknown language {language:?}");
        }
        Ok((timezone, keyboard, language))
    }

    /// An account that can still be taken: the name is free in the image's
    /// passwd and group files.
    fn check_name_free(&self, name: &str) -> Result<()> {
        let src = self.paths.etc_source();
        let taken = first_field_set(&read_or_empty(&src.join("passwd")))
            .union(&first_field_set(&read_or_empty(&src.join("group"))))
            .any(|n| n == name);
        if taken || RESERVED_NAMES.contains(&name) {
            bail!("the name {name:?} is already taken by the system");
        }
        Ok(())
    }

    // -- install ----------------------------------------------------------

    /// Validate an `install` request and claim the one install slot. The work
    /// is [`SetupService::execute`].
    pub fn prepare_install(&self, body: &Value) -> Result<Plan> {
        if self.mode() != Mode::Live {
            bail!("install is only available from the live session");
        }
        let disk_id = str_of(body, "diskId").ok_or_else(|| anyhow!("install needs a `diskId`"))?;
        let disk = self
            .disks()?
            .into_iter()
            .find(|d| d.id == disk_id)
            .ok_or_else(|| anyhow!("no such disk (it may have been unplugged)"))?;
        if str_of(body, "confirm") != Some(disk.model.as_str()) {
            bail!("the confirmation doesn't match the disk's model, so nothing was changed");
        }
        if disk.boot_medium {
            bail!("that disk holds the install medium or the running system");
        }
        if disk.too_small {
            bail!("that disk is too small: Pyxis needs at least 16 GiB");
        }
        let input = parse_account(body)?;
        self.check_name_free(&input.name)?;
        let (timezone, keyboard, language) = self.check_locale(body)?;
        let passphrase = match body.get("encryption") {
            None | Some(Value::Null) => None,
            Some(e) => {
                let p = str_of(e, "passphrase").unwrap_or("");
                if p.is_empty() {
                    bail!("the encryption passphrase can't be empty");
                }
                Some(p.to_string())
            }
        };
        let hash = hash_password_yescrypt(&input.password)?;

        let mut running = self.running.lock();
        if *running {
            bail!("an installation is already running");
        }
        *running = true;
        Ok(Plan {
            disk,
            account: Account { name: input.name, full_name: input.full_name, hash },
            timezone,
            keyboard,
            language,
            passphrase,
        })
    }

    /// `install`: validate, answer at once, run in a thread of its own.
    pub fn install(self: &Arc<Self>, body: &Value) -> Result<Value> {
        let plan = self.prepare_install(body)?;
        let svc = self.clone();
        std::thread::Builder::new()
            .name("pyxis-setup".into())
            .spawn(move || svc.execute(plan))
            .map_err(|e| {
                *self.running.lock() = false;
                anyhow!("can't start the installer: {e}")
            })?;
        Ok(json!({"ok": true, "started": true}))
    }

    fn progress(&self, step: Step, fraction: f64) {
        let (a, b) = step.span();
        let p = a + (b - a) * fraction.clamp(0.0, 1.0);
        (self.notify)(SIGNAL_SETUP_PROGRESS, json!({"step": step.as_str(), "progress": (p * 1000.0).round() / 1000.0}));
    }

    /// Run an accepted install to its end and signal the result.
    pub fn execute(&self, plan: Plan) {
        let _guard = RunningGuard(self);
        let mut run = Run { svc: self, plan, mounts: Vec::new(), luks_open: false };
        let result = run.install();
        run.cleanup();
        match result {
            Ok(()) => {
                info!("setup: install finished");
                (self.notify)(SIGNAL_SETUP_FINISHED, json!({"ok": true, "error": Value::Null}));
            }
            Err(e) => {
                warn!("setup: install failed at {}: {:#}", e.step.as_str(), e.source);
                (self.notify)(SIGNAL_SETUP_FINISHED, json!({"ok": false, "error": e.user}));
            }
        }
    }

    // -- first boot ---------------------------------------------------------

    pub fn create_account(&self, body: &Value) -> Result<Value> {
        if self.mode() != Mode::FirstBoot {
            bail!("createAccount is only available at first boot");
        }
        let input = parse_account(body)?;
        let (timezone, keyboard, language) = self.check_locale(body)?;
        let hash = hash_password_yescrypt(&input.password)?;
        let acct = Account { name: input.name, full_name: input.full_name, hash };
        let etc = self.paths.etc();
        let uid = write_account_files(&etc, &etc, &acct)?;
        write_locale_files(&etc, &etc, &timezone, &keyboard, &language)?;
        make_home(&self.paths.root.join("home").join(&acct.name), uid)?;
        write_atomic(&self.paths.session_user_file(), format!("{}\n", acct.name).as_bytes(), 0o644)?;
        crate::session_user::reload();
        Ok(json!({"ok": true, "reboot": true}))
    }
}

/// One install in flight: what it has mounted, so a failure can undo it.
struct Run<'a> {
    svc: &'a SetupService,
    plan: Plan,
    mounts: Vec<PathBuf>,
    luks_open: bool,
}

impl Run<'_> {
    fn runner(&self) -> &dyn SetupRunner {
        self.svc.runner.as_ref()
    }

    fn paths(&self) -> &Paths {
        &self.svc.paths
    }

    fn mount(&mut self, step: Step, args: &[&str], at_dir: &Path) -> std::result::Result<(), StepError> {
        at(step, fs::create_dir_all(at_dir).with_context(|| format!("creating {}", at_dir.display())))?;
        at(step, self.runner().run("mount", args, None))?;
        self.mounts.push(at_dir.to_path_buf());
        Ok(())
    }

    /// Undo what is mounted, newest first, and close the mapping. Best effort:
    /// a failed install must not leave the disk busy.
    fn cleanup(&mut self) {
        while let Some(dir) = self.mounts.pop() {
            let d = dir.to_string_lossy().into_owned();
            if let Err(e) = self.runner().run("umount", &[&d], None) {
                warn!("setup: umount {d}: {e:#}");
            }
        }
        if self.luks_open {
            if let Err(e) = self.runner().run("cryptsetup", &["close", "pyxis-data"], None) {
                warn!("setup: closing the data mapping: {e:#}");
            }
            self.luks_open = false;
        }
    }

    fn install(&mut self) -> std::result::Result<(), StepError> {
        let svc = self.svc;
        let channel = self.check_medium()?;

        let dev = self.plan.disk.path.clone();

        // 2. the disk
        svc.progress(Step::Partitioning, 0.0);
        let board = self.paths().board();
        let (esp, root_a, data) = match &board {
            Some(board) => board_step(Step::Partitioning, self.board_partitions(board, &dev, &channel.version))?,
            None => self.pc_partitions(&dev, &channel.version)?,
        };
        svc.progress(Step::Partitioning, 0.7);

        // 3. the data partition's filesystem, inside LUKS when asked for
        let data_dev = match self.plan.passphrase.clone() {
            Some(passphrase) => {
                svc.progress(Step::Encrypting, 0.0);
                at(Step::Encrypting, self.runner().run(DATA_LUKS, &["format", &data], Some(passphrase.as_bytes())))?;
                svc.progress(Step::Encrypting, 0.5);
                at(Step::Encrypting, self.runner().run(DATA_LUKS, &["open", &data], Some(passphrase.as_bytes())))?;
                self.luks_open = true;
                svc.progress(Step::Encrypting, 1.0);
                DATA_MAPPING.to_string()
            }
            None => data.clone(),
        };
        at(Step::Partitioning, self.runner().run("mkfs.ext4", &["-F", "-q", "-L", "pyxis-data", &data_dev], None))?;
        svc.progress(Step::Partitioning, 1.0);

        // 4. the system, into root A
        svc.progress(Step::Writing, 0.0);
        let mut last = -1.0;
        at(
            Step::Writing,
            self.svc.runner.write_image(&channel.root_xz, &root_a, &mut |p| {
                if p - last >= 0.01 || p >= 1.0 {
                    last = p;
                    svc.progress(Step::Writing, p);
                }
            }),
        )?;

        // 5. the ESP
        svc.progress(Step::Bootloader, 0.0);
        match &board {
            Some(board) => board_step(
                Step::Bootloader,
                self.runner().run(board, &["start", &esp, &root_a, &channel.boot.to_string_lossy()], None),
            )?,
            None => {
                let esp_dir = self.paths().esp_mount();
                at(Step::Bootloader, self.runner().run("mkfs.vfat", &["-F", "32", "-n", "PYXIS-ESP", &esp], None))?;
                self.mount(Step::Bootloader, &[&esp, &esp_dir.to_string_lossy()], &esp_dir)?;
                let esp_arg = format!("--esp-path={}", esp_dir.display());
                at(Step::Bootloader, self.runner().run("bootctl", &["install", &esp_arg], None))?;
                svc.progress(Step::Bootloader, 0.5);
                self.copy_boot_files(&channel, &esp_dir)?;
            }
        }
        svc.progress(Step::Bootloader, 1.0);

        // 6. the data partition's contents and the account
        svc.progress(Step::Account, 0.0);
        let target = self.paths().data_mount();
        self.mount(Step::Account, &[&data_dev, &target.to_string_lossy()], &target)?;
        self.copy_var(&target)?;
        svc.progress(Step::Account, 0.7);
        at(Step::Account, self.write_state(&target))?;
        svc.progress(Step::Account, 1.0);

        // 7. done
        svc.progress(Step::Finishing, 0.0);
        at(Step::Finishing, self.runner().run("sync", &[], None))?;
        self.cleanup();
        svc.progress(Step::Finishing, 1.0);
        Ok(())
    }

    /// The whole disk, as a PC has it: (ESP, root A, data).
    fn pc_partitions(&self, dev: &str, version: &str) -> std::result::Result<(String, String, String), StepError> {
        let script = format!(
            "label: gpt\n\
             size=1GiB, type={ESP_TYPE}, name=\"PYXIS-ESP\"\n\
             size=3GiB, type={ROOT_TYPE}, name=\"pyxis_{version}\"\n\
             size=3GiB, type={ROOT_TYPE}, name=\"_empty\"\n\
             type={DATA_TYPE}, name=\"pyxis-data\"\n"
        );
        at(Step::Partitioning, self.runner().run("wipefs", &["-a", dev], None))?;
        self.svc.progress(Step::Partitioning, 0.4);
        at(Step::Partitioning, self.runner().run("sfdisk", &["--wipe", "always", dev], Some(script.as_bytes())))?;
        at(Step::Partitioning, self.runner().run("udevadm", &["settle"], None))?;
        Ok((partition_path(dev, 1), partition_path(dev, 2), partition_path(dev, 4)))
    }

    /// What the machine's own program made of the disk. Only partitions of that
    /// disk are taken from it: they are formatted next.
    fn board_partitions(&self, board: &str, dev: &str, version: &str) -> Result<(String, String, String)> {
        let out = self.runner().output(board, &["partition", dev, version])?;
        let p: Vec<&str> = out.split_whitespace().collect();
        let own = |s: &str| {
            s.strip_prefix(dev).is_some_and(|n| {
                let n = n.strip_prefix('p').unwrap_or(n);
                !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit())
            })
        };
        match p[..] {
            [esp, root, data] if own(esp) && own(root) && own(data) && esp != root && root != data && esp != data => {
                Ok((esp.into(), root.into(), data.into()))
            }
            _ => bail!("{board} partition {dev} answered {out:?}"),
        }
    }

    /// Step 1: the medium is there, signed, and its files are what the
    /// signature says.
    fn check_medium(&mut self) -> std::result::Result<Channel, StepError> {
        let svc = self.svc;
        svc.progress(Step::Checking, 0.0);
        let dev = match at(Step::Checking, self.runner().find_medium())? {
            Some(d) => d,
            None => {
                return Err(StepError {
                    step: Step::Checking,
                    user: "The install medium was not found. Plug it back in. Nothing was changed on your disk.".into(),
                    source: anyhow!("no /dev/disk/by-label/PYXIS_*"),
                })
            }
        };
        let mnt = self.paths().medium_mount();
        self.mount(Step::Checking, &["-o", "ro", &dev, &mnt.to_string_lossy()], &mnt)?;
        let chan = mnt.join("pyxis");
        let (sums, sig) = (chan.join("SHA256SUMS"), chan.join("SHA256SUMS.gpg"));
        let ring = self.paths().pubring();
        at_with(
            Step::Checking,
            "The install medium's signature could not be verified. Write the USB drive again. Nothing was changed on your disk.",
            self.runner().run(
                "gpgv",
                &["--keyring", &ring.to_string_lossy(), &sig.to_string_lossy(), &sums.to_string_lossy()],
                None,
            ),
        )?;
        svc.progress(Step::Checking, 0.3);

        let version = at(Step::Checking, newest_version(&chan))?;
        let root_name = format!("pyxis_{version}.root.raw.xz");
        let boot_name = match self.paths().board() {
            Some(_) => format!("pyxis_{version}.boot.tar"),
            None => format!("pyxis_{version}.efi"),
        };
        let listed = parse_sums(&read_or_empty(&sums));
        for (i, name) in [&root_name, &boot_name].into_iter().enumerate() {
            let check = (|| -> Result<()> {
                let want = listed.get(name.as_str()).ok_or_else(|| anyhow!("{name} is not in SHA256SUMS"))?;
                let got = sha256_file(&chan.join(name))?;
                if &got != want {
                    bail!("{name} doesn't match SHA256SUMS");
                }
                Ok(())
            })();
            at_with(
                Step::Checking,
                "A file on the install medium doesn't match its signature. Write the USB drive again. Nothing was changed on your disk.",
                check,
            )?;
            svc.progress(Step::Checking, 0.3 + 0.35 * (i as f64 + 1.0));
        }
        Ok(Channel { version, root_xz: chan.join(&root_name), boot: chan.join(&boot_name) })
    }

    /// The UKI with its boot tries, the recovery UKI and `loader.conf`.
    fn copy_boot_files(&self, channel: &Channel, esp: &Path) -> std::result::Result<(), StepError> {
        let linux = esp.join("EFI/Linux");
        at(
            Step::Bootloader,
            (|| -> Result<()> {
                fs::create_dir_all(&linux)?;
                fs::copy(&channel.boot, linux.join(format!("pyxis_{}+{UKI_TRIES}.efi", channel.version)))
                    .context("copying the system's boot entry")?;
                let medium = self.paths().medium_mount();
                match RECOVERY_CANDIDATES.iter().map(|c| medium.join(c)).find(|p| p.is_file()) {
                    Some(rec) => {
                        fs::copy(rec, linux.join("pyxis-recovery.efi")).context("copying the recovery entry")?;
                    }
                    None => warn!("setup: no recovery UKI on the medium; installed without one"),
                }
                fs::create_dir_all(esp.join("loader"))?;
                fs::write(esp.join("loader/loader.conf"), LOADER_CONF)?;
                Ok(())
            })(),
        )
    }

    /// The image's own `/var` onto the data partition. The live root's `/var`
    /// is a tmpfs, so a non-recursive bind of `/` shows the directory under it.
    fn copy_var(&mut self, target: &Path) -> std::result::Result<(), StepError> {
        let live = self.paths().live_root_mount();
        let root = self.paths().root.to_string_lossy().into_owned();
        self.mount(Step::Account, &["--bind", &root, &live.to_string_lossy()], &live)?;
        // Into the partition's root: it is mounted at /var (as the image's
        // repart copies it, `CopyFiles=/var:/`).
        let (from, to) = (format!("{}/var/.", live.display()), format!("{}/", target.display()));
        let copied = at(Step::Account, self.runner().run("cp", &["-a", &from, &to], None));
        // The bind is not needed past the copy.
        if let Some(pos) = self.mounts.iter().position(|m| *m == live) {
            self.mounts.remove(pos);
            let _ = self.runner().run("umount", &[&live.to_string_lossy()], None);
        }
        copied
    }

    /// The account, locale and session user, in the `/etc` overlay's upper.
    fn write_state(&self, target: &Path) -> Result<()> {
        let upper = Paths::etc_upper_in(target);
        let src = self.paths().etc_source();
        let uid = write_account_files(&src, &upper, &self.plan.account)?;
        write_locale_files(&src, &upper, &self.plan.timezone, &self.plan.keyboard, &self.plan.language)?;
        make_home(&target.join("home").join(&self.plan.account.name), uid)?;
        write_atomic(&target.join("lib/pyxis/session-user"), format!("{}\n", self.plan.account.name).as_bytes(), 0o644)?;
        Ok(())
    }
}

/// `<hash>  <file>` (or `<hash> *<file>`) lines.
fn parse_sums(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|l| {
            let (hash, name) = l.split_once(char::is_whitespace)?;
            Some((name.trim().trim_start_matches('*').to_string(), hash.to_ascii_lowercase()))
        })
        .collect()
}

/// The newest `pyxis_<ver>.root.raw.xz` in the channel directory.
fn newest_version(chan: &Path) -> Result<String> {
    let mut versions: Vec<String> = fs::read_dir(chan)
        .with_context(|| format!("reading {}", chan.display()))?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_prefix("pyxis_")?.strip_suffix(".root.raw.xz").map(String::from)
        })
        .collect();
    versions.sort_by(|a, b| super::update::compare_versions(a, b));
    versions.pop().ok_or_else(|| anyhow!("no pyxis_<version>.root.raw.xz in {}", chan.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- the fake runner -------------------------------------------------

    #[derive(Default)]
    struct Fake {
        calls: Mutex<Vec<String>>,
        stdin: Mutex<Vec<(String, Vec<u8>)>>,
        /// A call whose recorded line contains this fails.
        fail_on: Mutex<Option<String>>,
        lsblk: Mutex<String>,
        medium: Mutex<Option<String>>,
        /// What the machine's own program answers to `partition`.
        board: Mutex<String>,
    }

    impl Fake {
        fn new(lsblk: &str) -> Arc<Self> {
            let f = Fake::default();
            *f.lsblk.lock() = lsblk.to_string();
            *f.medium.lock() = Some("/dev/sda1".to_string());
            Arc::new(f)
        }
        fn record(&self, line: String) -> Result<()> {
            self.calls.lock().push(line.clone());
            match &*self.fail_on.lock() {
                Some(f) if line.contains(f.as_str()) => Err(anyhow!("{line} failed (fake)")),
                _ => Ok(()),
            }
        }
        fn calls(&self) -> Vec<String> {
            self.calls.lock().clone()
        }
    }

    impl SetupRunner for Fake {
        fn output(&self, program: &str, args: &[&str]) -> Result<String> {
            match program {
                "lsblk" => Ok(self.lsblk.lock().clone()),
                "locale" => Ok("C\nC.utf8\nPOSIX\nen_US.utf8\nfr_FR.utf8\nde_DE.utf8\n".into()),
                p if p.ends_with("/setup-board") => {
                    self.record(format!("setup-board {}", args.join(" ")))?;
                    Ok(self.board.lock().clone())
                }
                _ => bail!("unexpected output call {program} {args:?}"),
            }
        }
        fn run(&self, program: &str, args: &[&str], stdin: Option<&[u8]>) -> Result<()> {
            let line = format!("{program} {}", args.join(" "));
            if let Some(s) = stdin {
                self.stdin.lock().push((line.clone(), s.to_vec()));
            }
            self.record(line)
        }
        fn disk_ids(&self) -> Result<BTreeMap<String, Vec<String>>> {
            let mut m = BTreeMap::new();
            m.insert("/dev/sdb".to_string(), vec!["ata-FAKE_DISK_123".to_string(), "wwn-0x5000c500aaaa0001".to_string()]);
            m.insert("/dev/sda".to_string(), vec!["usb-Medium_0:0".to_string()]);
            Ok(m)
        }
        fn find_medium(&self) -> Result<Option<String>> {
            self.calls.lock().push("find_medium".into());
            Ok(self.medium.lock().clone())
        }
        fn write_image(&self, image: &Path, dev: &str, progress: &mut dyn FnMut(f64)) -> Result<()> {
            progress(0.5);
            progress(1.0);
            self.record(format!("write_image {} {dev}", image.display()))
        }
    }

    const LSBLK: &str = r#"{
      "blockdevices": [
        {"name":"loop0","path":"/dev/loop0","type":"loop","size":1000000,"model":null,"vendor":null,"rm":false,"tran":null,"label":null,"mountpoints":["/"]},
        {"name":"sr0","path":"/dev/sr0","type":"rom","size":900000000,"model":"QEMU DVD-ROM","vendor":"QEMU","rm":true,"tran":"sata","label":"PYXIS_0_7_0","mountpoints":[null]},
        {"name":"zram0","path":"/dev/zram0","type":"disk","size":4294967296,"model":null,"vendor":null,"rm":false,"tran":null,"label":null,"mountpoints":["[SWAP]"]},
        {"name":"sda","path":"/dev/sda","type":"disk","size":8589934592,"model":"Cruzer Blade","vendor":"SanDisk","rm":"1","tran":"usb","label":null,"mountpoints":[null],
         "children":[{"name":"sda1","path":"/dev/sda1","type":"part","size":900000000,"label":"PYXIS_0_7_0","mountpoints":["/run/pyxis/medium"]}]},
        {"name":"sdb","path":"/dev/sdb","type":"disk","size":107374182400,"model":"Fake Disk 100","vendor":"ATA","rm":false,"tran":"sata","label":null,"mountpoints":[null]},
        {"name":"sdc","path":"/dev/sdc","type":"disk","size":8000000000,"model":"Tiny","vendor":"ATA","rm":false,"tran":"sata","label":null,"mountpoints":[null]}
      ]}"#;

    const ZONE_TAB: &str = "#c\nFR\t+4852+00220\tEurope/Paris\nUS\t+404251-0740023\tAmerica/New_York\n";
    const EVDEV: &str = "! model\n  pc105  Generic\n\n! layout\n  us   English (US)\n  fr   French\n  de   German\n\n! variant\n  dvorak us: Dvorak\n";
    const PASSWD: &str = "root:x:0:0:root:/root:/bin/bash\nnobody:x:65534:65534:nobody:/nonexistent:/usr/sbin/nologin\ngeckouser:x:1000:1000:Gecko:/home/geckouser:/bin/bash\npyxisapp:x:1001:1001:App:/home/pyxisapp:/bin/bash\n";
    const GROUP: &str = "root:x:0:\nshadow:x:42:\nvideo:x:44:geckouser\naudio:x:29:\nrender:x:105:\ninput:x:106:\ngeckouser:x:1000:\npyxisapp:x:1001:\n";

    struct Fx {
        dir: tempfile::TempDir,
        fake: Arc<Fake>,
        svc: Arc<SetupService>,
        signals: Arc<Mutex<Vec<(String, Value)>>>,
    }

    impl Fx {
        fn root(&self) -> &Path {
            self.dir.path()
        }
        fn paths(&self) -> Paths {
            Paths::with_root(self.root())
        }
        fn finished(&self) -> Value {
            self.signals.lock().iter().rev().find(|(n, _)| n == SIGNAL_SETUP_FINISHED).expect("SetupFinished").1.clone()
        }
    }

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    /// A root that is a live session with a signed medium mounted under the
    /// work dir (files only; the fake does the mounting).
    fn fixture(cmdline: &str) -> Fx {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        put(r, "proc/cmdline", cmdline);
        put(r, "etc/passwd", PASSWD);
        put(r, "etc/group", GROUP);
        put(r, "etc/shadow", "root:*:19000:0:99999:7:::\ngeckouser:*:19000:0:99999:7:::\n");
        put(r, "etc/gshadow", "root:*::\nvideo:!::geckouser\naudio:!::\nrender:!::\ninput:!::\n");
        put(r, "etc/default/keyboard", "XKBMODEL=pc105\nXKBLAYOUT=gb\n");
        put(r, "usr/share/zoneinfo/zone1970.tab", ZONE_TAB);
        put(r, "usr/share/X11/xkb/rules/evdev.lst", EVDEV);
        put(r, "usr/lib/os-release", "NAME=Pyxis\nIMAGE_VERSION=0.7.0\n");
        // the medium, as mounted
        let chan = Paths::with_root(r).medium_mount().join("pyxis");
        fs::create_dir_all(&chan).unwrap();
        fs::write(chan.join("pyxis_0.7.0.root.raw.xz"), b"rootfs").unwrap();
        fs::write(chan.join("pyxis_0.7.0.efi"), b"uki").unwrap();
        fs::write(chan.join("pyxis_0.6.0.root.raw.xz"), b"old").unwrap();
        fs::write(chan.join("SHA256SUMS.gpg"), b"sig").unwrap();
        let sums = format!(
            "{}  pyxis_0.7.0.root.raw.xz\n{} *pyxis_0.7.0.efi\n",
            sha256_file(&chan.join("pyxis_0.7.0.root.raw.xz")).unwrap(),
            sha256_file(&chan.join("pyxis_0.7.0.efi")).unwrap()
        );
        fs::write(chan.join("SHA256SUMS"), sums).unwrap();
        fs::write(Paths::with_root(r).medium_mount().join("pyxis-recovery.efi"), b"recovery").unwrap();

        let fake = Fake::new(LSBLK);
        let signals: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
        let sig = signals.clone();
        let svc = SetupService::new(
            Paths::with_root(r),
            fake.clone(),
            Arc::new(move |n, v| sig.lock().push((n.to_string(), v))),
        );
        Fx { dir, fake, svc, signals }
    }

    fn live() -> Fx {
        fixture("BOOT_IMAGE=/vmlinuz root=PARTLABEL=pyxis_0.7.0 ro pyxis.live=1 quiet\n")
    }

    fn sdb_id() -> String {
        disk_id("wwn-0x5000c500aaaa0001")
    }

    fn request(extra: Value) -> Value {
        let mut b = json!({
            "diskId": sdb_id(),
            "confirm": "Fake Disk 100",
            "account": {"name": "ada", "fullName": "Ada Lovelace", "password": "correct horse"},
            "timezone": "Europe/Paris",
            "keyboard": "fr",
            "language": "en_US.UTF-8",
            "encryption": null,
        });
        for (k, v) in extra.as_object().unwrap() {
            b[k] = v.clone();
        }
        b
    }

    fn err_of(r: Result<Plan>) -> String {
        match r {
            Ok(_) => panic!("expected a refusal"),
            Err(e) => format!("{e:#}"),
        }
    }

    // ---- mode ------------------------------------------------------------

    #[test]
    fn mode_is_live_first_boot_installed_or_dev_image() {
        let fx = live();
        assert_eq!(fx.svc.get_mode(), json!({"mode": "live", "version": "0.7.0"}));

        let fx = fixture("root=PARTLABEL=pyxis_0.7.0 ro quiet\n");
        assert_eq!(fx.svc.mode(), Mode::FirstBoot);
        put(fx.root(), "var/lib/pyxis/session-user", "ada\n");
        assert_eq!(fx.svc.mode(), Mode::Installed);

        let fx = fixture("root=PARTLABEL=pyxis_0.7.0 ro\n");
        put(fx.root(), "etc/pyxis/dev-image", "");
        assert_eq!(fx.svc.mode(), Mode::Installed, "the dev image keeps geckouser");

        // A token that merely contains the flag is not the flag.
        let fx = fixture("root=x pyxis.live=10 xpyxis.live=1\n");
        assert_eq!(fx.svc.mode(), Mode::FirstBoot);
    }

    // ---- listings --------------------------------------------------------

    #[test]
    fn disks_are_listed_with_stable_ids_and_flags() {
        let fx = live();
        let v = fx.svc.list_disks().unwrap();
        let disks = v["disks"].as_array().unwrap();
        // loop, rom and zram are gone.
        let models: Vec<&str> = disks.iter().map(|d| d["model"].as_str().unwrap()).collect();
        assert_eq!(models, ["Cruzer Blade", "Fake Disk 100", "Tiny"]);
        let by = |m: &str| disks.iter().find(|d| d["model"] == m).unwrap();
        // The id hashes the wwn by-id name, not the path.
        assert_eq!(by("Fake Disk 100")["id"], sdb_id());
        assert_eq!(by("Fake Disk 100")["id"].as_str().unwrap().len(), 16);
        assert_eq!(by("Fake Disk 100")["bootMedium"], false);
        assert_eq!(by("Fake Disk 100")["tooSmall"], false);
        assert_eq!(by("Fake Disk 100")["transport"], "sata");
        assert_eq!(by("Fake Disk 100")["sizeBytes"], 107374182400u64);
        // The USB stick holds the medium: a child's label, "1" for rm.
        assert_eq!(by("Cruzer Blade")["bootMedium"], true);
        assert_eq!(by("Cruzer Blade")["removable"], true);
        assert_eq!(by("Cruzer Blade")["tooSmall"], true);
        assert_eq!(by("Tiny")["tooSmall"], true);
        // No path anywhere.
        assert!(!v.to_string().contains("/dev/"));
        // Stable: asking again gives the same ids.
        assert_eq!(fx.svc.list_disks().unwrap(), v);
    }

    #[test]
    fn a_disk_with_no_by_id_names_falls_back_to_lsblk_and_the_root_disk_is_flagged() {
        let lsblk = r#"{"blockdevices":[
          {"name":"nvme0n1","path":"/dev/nvme0n1","type":"disk","size":512110190592,"model":"WD","vendor":null,"rm":false,"tran":"nvme","serial":"S1","mountpoints":[null],
           "children":[{"name":"nvme0n1p2","type":"part","size":1,"mountpoints":["/"]}]},
          {"name":"vda","path":"/dev/vda","type":"disk","size":34359738368,"model":null,"rm":false,"mountpoints":[null]}]}"#;
        let disks = parse_disks(lsblk, &BTreeMap::new()).unwrap();
        assert_eq!(disks.len(), 2);
        assert!(disks[0].boot_medium, "the disk holding / is the running system's");
        assert_eq!(disks[0].id, disk_id("serial-S1"));
        assert_eq!(disks[1].model, NO_MODEL);
        assert!(!disks[1].too_small);
        assert!(parse_disks("not json", &BTreeMap::new()).is_err());
    }

    #[test]
    fn partition_paths_follow_the_kernels_naming() {
        assert_eq!(partition_path("/dev/sdb", 4), "/dev/sdb4");
        assert_eq!(partition_path("/dev/nvme0n1", 2), "/dev/nvme0n1p2");
        assert_eq!(partition_path("/dev/mmcblk0", 1), "/dev/mmcblk0p1");
    }

    #[test]
    fn keyboards_come_from_the_layout_section_of_evdev_lst() {
        let fx = live();
        let v = fx.svc.list_keyboards().unwrap();
        assert_eq!(v["layouts"], json!([
            {"id": "us", "name": "English (US)"}, {"id": "fr", "name": "French"}, {"id": "de", "name": "German"}
        ]));
        std::fs::remove_file(fx.root().join("usr/share/X11/xkb/rules/evdev.lst")).unwrap();
        assert!(fx.svc.list_keyboards().is_err());
    }

    #[test]
    fn languages_are_the_images_utf8_locales() {
        let fx = live();
        let v = fx.svc.list_languages().unwrap();
        let ids: Vec<&str> = v["languages"].as_array().unwrap().iter().map(|l| l["id"].as_str().unwrap()).collect();
        // Sorted by display name; C, POSIX and non-UTF-8 entries are not languages.
        assert_eq!(ids, vec!["en_US.UTF-8", "fr_FR.UTF-8", "de_DE.UTF-8"]);
        assert_eq!(v["languages"][0]["name"], "English (US)");
    }

    // ---- install refusals --------------------------------------------------

    #[test]
    fn install_refuses_everything_it_should() {
        // Wrong mode.
        let fx = fixture("root=x ro\n");
        assert!(err_of(fx.svc.prepare_install(&request(json!({})))).contains("live session"));
        let fx = live();
        let go = |extra: Value| err_of(fx.svc.prepare_install(&request(extra)));

        assert!(go(json!({"confirm": "fake disk 100"})).contains("confirmation"), "case matters");
        assert!(go(json!({"confirm": ""})).contains("confirmation"));
        assert!(go(json!({"diskId": "0123456789abcdef"})).contains("no such disk"));
        // The boot medium, even with the right confirmation.
        let stick = parse_disks(LSBLK, &fx.fake.disk_ids().unwrap()).unwrap().into_iter().find(|d| d.model == "Cruzer Blade").unwrap();
        assert!(go(json!({"diskId": stick.id, "confirm": "Cruzer Blade"})).contains("install medium"));
        let tiny = parse_disks(LSBLK, &fx.fake.disk_ids().unwrap()).unwrap().into_iter().find(|d| d.model == "Tiny").unwrap();
        assert!(go(json!({"diskId": tiny.id, "confirm": "Tiny"})).contains("too small"));
        // The account.
        for bad in ["Ada", "1ada", "", "a b", "ada:x", "root", "geckouser", "video", &"a".repeat(33)] {
            let e = go(json!({"account": {"name": bad, "fullName": "x", "password": "p"}}));
            assert!(e.contains("user name") || e.contains("taken"), "{bad}: {e}");
        }
        assert!(go(json!({"account": {"name": "ada", "fullName": "x", "password": ""}})).contains("password"));
        assert!(go(json!({"account": {"name": "ada", "fullName": "x"}})).contains("password"));
        // Time zone, keyboard, language.
        assert!(go(json!({"timezone": "Mars/Base"})).contains("time zone"));
        assert!(go(json!({"timezone": "../../etc/passwd"})).contains("time zone"));
        assert!(go(json!({"keyboard": "klingon"})).contains("keyboard"));
        assert!(go(json!({"language": "tlh_KL.UTF-8"})).contains("language"));
        // Encryption with an empty passphrase.
        assert!(go(json!({"encryption": {"passphrase": ""}})).contains("passphrase"));
        // Nothing was started by any of it.
        assert!(fx.fake.calls().iter().all(|c| c == "find_medium" || !c.contains("wipefs")));
        assert!(!*fx.svc.running.lock());

        // One at a time: the second is refused while the first holds the slot.
        let first = fx.svc.prepare_install(&request(json!({}))).unwrap();
        assert!(go(json!({})).contains("already running"));
        fx.svc.execute(first);
        assert!(!*fx.svc.running.lock(), "the slot is free again");
        fx.svc.prepare_install(&request(json!({}))).unwrap();
    }

    // ---- the command sequence ------------------------------------------------

    fn mnt(fx: &Fx, name: &str) -> String {
        fx.paths().work.join(name).display().to_string()
    }

    fn sfdisk_script() -> String {
        format!(
            "label: gpt\nsize=1GiB, type={ESP_TYPE}, name=\"PYXIS-ESP\"\nsize=3GiB, type={ROOT_TYPE}, name=\"pyxis_0.7.0\"\nsize=3GiB, type={ROOT_TYPE}, name=\"_empty\"\ntype={DATA_TYPE}, name=\"pyxis-data\"\n"
        )
    }

    #[test]
    fn a_plain_install_runs_exactly_these_commands_in_order() {
        let fx = live();
        let plan = fx.svc.prepare_install(&request(json!({}))).unwrap();
        fx.svc.execute(plan);
        let fin = fx.finished();
        assert_eq!(fin, json!({"ok": true, "error": null}), "{:?}", fx.fake.calls());

        let (medium, esp, target, livemnt) = (mnt(&fx, "medium"), mnt(&fx, "esp"), mnt(&fx, "target"), mnt(&fx, "live-root"));
        let chan = format!("{medium}/pyxis");
        let root = fx.root().display();
        let expected = vec![
            "find_medium".to_string(),
            format!("mount -o ro /dev/sda1 {medium}"),
            format!("gpgv --keyring {root}/usr/lib/systemd/import-pubring.gpg {chan}/SHA256SUMS.gpg {chan}/SHA256SUMS"),
            "wipefs -a /dev/sdb".into(),
            "sfdisk --wipe always /dev/sdb".into(),
            "udevadm settle".into(),
            "mkfs.ext4 -F -q -L pyxis-data /dev/sdb4".into(),
            format!("write_image {chan}/pyxis_0.7.0.root.raw.xz /dev/sdb2"),
            "mkfs.vfat -F 32 -n PYXIS-ESP /dev/sdb1".into(),
            format!("mount /dev/sdb1 {esp}"),
            format!("bootctl install --esp-path={esp}"),
            format!("mount /dev/sdb4 {target}"),
            // the bind of the live root, its copy and its release
            format!("mount --bind {root} {livemnt}"),
            format!("cp -a {livemnt}/var/. {target}/"),
            format!("umount {livemnt}"),
            "sync ".into(),
            // cleanup, newest first
            format!("umount {target}"),
            format!("umount {esp}"),
            format!("umount {medium}"),
        ];
        // The bind comes after the data mount in this build of the plan.
        let calls = fx.fake.calls();
        assert_eq!(calls, expected, "\n{calls:#?}");

        // The sfdisk script went in on stdin, the GPT of §1.
        let stdin = fx.fake.stdin.lock();
        assert_eq!(stdin.len(), 1);
        assert_eq!(String::from_utf8_lossy(&stdin[0].1), sfdisk_script());

        // The boot files: the UKI with three tries, recovery, loader.conf.
        let esp_dir = fx.paths().esp_mount();
        assert_eq!(fs::read(esp_dir.join("EFI/Linux/pyxis_0.7.0+3.efi")).unwrap(), b"uki");
        assert_eq!(fs::read(esp_dir.join("EFI/Linux/pyxis-recovery.efi")).unwrap(), b"recovery");
        assert_eq!(fs::read_to_string(esp_dir.join("loader/loader.conf")).unwrap(), LOADER_CONF);
        // systemd-boot obeys a `default` even when that entry has no tries left, which would keep
        // a broken system restarting instead of reaching Recovery.
        assert!(!LOADER_CONF.contains("default"));

        // Progress is monotone, ends at 1 and names the contract's steps.
        let sigs = fx.signals.lock();
        let mut last = -1.0;
        let mut steps = Vec::new();
        for (n, v) in sigs.iter().filter(|(n, _)| n == SIGNAL_SETUP_PROGRESS) {
            assert_eq!(n, SIGNAL_SETUP_PROGRESS);
            let p = v["progress"].as_f64().unwrap();
            assert!(p >= last, "{p} < {last}");
            last = p;
            let s = v["step"].as_str().unwrap().to_string();
            if steps.last() != Some(&s) {
                steps.push(s);
            }
        }
        assert_eq!(last, 1.0);
        assert_eq!(steps, ["checking", "partitioning", "writing", "bootloader", "account", "finishing"]);
        assert_eq!(sigs.last().unwrap().0, SIGNAL_SETUP_FINISHED);
    }

    #[test]
    fn an_encrypted_install_formats_opens_and_closes_the_mapping_with_the_passphrase_on_stdin() {
        let fx = live();
        let plan = fx.svc.prepare_install(&request(json!({"encryption": {"passphrase": "hunter2 hunter2"}}))).unwrap();
        fx.svc.execute(plan);
        assert_eq!(fx.finished()["ok"], true, "{:?}", fx.fake.calls());
        let calls = fx.fake.calls();
        let at = |needle: &str| calls.iter().position(|c| c.contains(needle)).unwrap_or_else(|| panic!("{needle} in {calls:#?}"));

        assert!(at("sfdisk") < at(&format!("{DATA_LUKS} format /dev/sdb4")));
        assert!(at(&format!("{DATA_LUKS} format /dev/sdb4")) < at(&format!("{DATA_LUKS} open /dev/sdb4")));
        assert!(at(&format!("{DATA_LUKS} open /dev/sdb4")) < at(&format!("mkfs.ext4 -F -q -L pyxis-data {DATA_MAPPING}")));
        assert!(at(&format!("mkfs.ext4 -F -q -L pyxis-data {DATA_MAPPING}")) < at("write_image"));
        assert!(calls.contains(&format!("mount {DATA_MAPPING} {}", mnt(&fx, "target"))));
        // The raw partition is never given a filesystem or mounted.
        assert!(!calls.iter().any(|c| c.contains("mkfs.ext4") && c.ends_with("/dev/sdb4")));
        assert!(!calls.iter().any(|c| c.starts_with("mount /dev/sdb4")));
        // The mapping is closed after the last umount.
        assert_eq!(calls.last().unwrap(), "cryptsetup close pyxis-data");

        // The passphrase is on stdin of exactly the two helper calls, nowhere in argv.
        assert!(!calls.iter().any(|c| c.contains("hunter2")));
        let stdin = fx.fake.stdin.lock();
        let with_pass: Vec<&String> = stdin.iter().filter(|(_, s)| s == b"hunter2 hunter2").map(|(l, _)| l).collect();
        assert_eq!(with_pass.len(), 2);
        assert!(with_pass[0].contains("format") && with_pass[1].contains("open"));
        // And the account's password is never handed to any command.
        assert!(!stdin.iter().any(|(_, s)| String::from_utf8_lossy(s).contains("correct horse")));
        assert!(fx.signals.lock().iter().any(|(_, v)| v["step"] == "encrypting"));
    }

    // ---- failure ------------------------------------------------------------

    #[test]
    fn a_failing_step_ends_in_a_sentence_and_undoes_its_mounts() {
        for (needle, step_word) in [
            ("gpgv", "signature"),
            ("wipefs", "disk"),
            ("sfdisk", "disk"),
            ("write_image", "written"),
            ("bootctl", "boot loader"),
            ("cp -a", "account"),
            ("mkfs.vfat", "boot loader"),
        ] {
            let fx = live();
            *fx.fake.fail_on.lock() = Some(needle.to_string());
            fx.svc.execute(fx.svc.prepare_install(&request(json!({}))).unwrap());
            let fin = fx.finished();
            assert_eq!(fin["ok"], false, "{needle}");
            let sentence = fin["error"].as_str().unwrap();
            assert!(sentence.ends_with('.') && sentence.contains(step_word), "{needle}: {sentence}");
            assert!(!sentence.contains("fake") && !sentence.contains("/dev/"), "{sentence}");
            // No SetupFinished ok:true after it, and the medium is released.
            let calls = fx.fake.calls();
            assert_eq!(calls.last().unwrap().split(' ').next().unwrap(), "umount", "{needle}: {calls:#?}");
            assert!(calls.contains(&format!("umount {}", mnt(&fx, "medium"))), "{needle}");
            assert!(!*fx.svc.running.lock());
        }
    }

    #[test]
    fn a_missing_medium_or_a_corrupt_file_stops_before_anything_is_written() {
        let fx = live();
        *fx.fake.medium.lock() = None;
        fx.svc.execute(fx.svc.prepare_install(&request(json!({}))).unwrap());
        assert_eq!(fx.finished()["ok"], false);
        assert!(fx.finished()["error"].as_str().unwrap().contains("not found"));
        assert!(!fx.fake.calls().iter().any(|c| c.starts_with("wipefs")));

        let fx = live();
        let chan = fx.paths().medium_mount().join("pyxis");
        fs::write(chan.join("pyxis_0.7.0.root.raw.xz"), b"tampered").unwrap();
        fx.svc.execute(fx.svc.prepare_install(&request(json!({}))).unwrap());
        assert_eq!(fx.finished()["ok"], false);
        assert!(fx.finished()["error"].as_str().unwrap().contains("doesn't match"));
        assert!(!fx.fake.calls().iter().any(|c| c.starts_with("wipefs")), "a bad medium writes nothing");

        // A passing signature isn't enough when a file is missing from the sums.
        let fx = live();
        fs::write(fx.paths().medium_mount().join("pyxis/SHA256SUMS"), "").unwrap();
        fx.svc.execute(fx.svc.prepare_install(&request(json!({}))).unwrap());
        assert_eq!(fx.finished()["ok"], false);
    }

    // ---- a machine that isn't a PC ------------------------------------------

    /// A live session on a machine with a program of its own for the disk.
    fn board(answer: &str) -> Fx {
        let fx = live();
        put(fx.root(), BOARD, "#!/bin/sh\n");
        *fx.fake.board.lock() = answer.to_string();
        let chan = fx.paths().medium_mount().join("pyxis");
        fs::remove_file(chan.join("pyxis_0.7.0.efi")).unwrap();
        fs::write(chan.join("pyxis_0.7.0.boot.tar"), b"start files").unwrap();
        let sums = ["pyxis_0.7.0.root.raw.xz", "pyxis_0.7.0.boot.tar"]
            .map(|n| format!("{}  {n}\n", sha256_file(&chan.join(n)).unwrap()));
        fs::write(chan.join("SHA256SUMS"), sums.concat()).unwrap();
        fx
    }

    #[test]
    fn a_machine_with_its_own_program_never_has_its_whole_disk_erased() {
        let fx = board("/dev/sdb1 /dev/sdb3 /dev/sdb7\n");
        fx.svc.execute(fx.svc.prepare_install(&request(json!({}))).unwrap());
        assert_eq!(fx.finished(), json!({"ok": true, "error": null}), "{:?}", fx.fake.calls());
        let calls = fx.fake.calls();
        let chan = format!("{}/pyxis", mnt(&fx, "medium"));
        let own: Vec<&String> = calls.iter().filter(|c| c.contains("setup-board")).collect();
        assert_eq!(own.len(), 2);
        assert_eq!(own[0], "setup-board partition /dev/sdb 0.7.0");
        assert!(own[1].ends_with(&format!("setup-board start /dev/sdb1 /dev/sdb3 {chan}/pyxis_0.7.0.boot.tar")));
        for never in ["wipefs", "sfdisk", "mkfs.vfat", "bootctl"] {
            assert!(!calls.iter().any(|c| c.starts_with(never)), "{never}: {calls:?}");
        }
        for (what, before) in [
            ("mkfs.ext4 -F -q -L pyxis-data /dev/sdb7".to_string(), "write_image"),
            (format!("write_image {chan}/pyxis_0.7.0.root.raw.xz /dev/sdb3"), "setup-board start"),
        ] {
            let at = |s: &str| calls.iter().position(|c| c.contains(s)).unwrap_or_else(|| panic!("no {s}: {calls:?}"));
            assert!(at(&what) < at(before));
        }
    }

    #[test]
    fn only_partitions_of_the_chosen_disk_are_taken_from_it() {
        for answer in [
            "", "/dev/sdb1 /dev/sdb3", "/dev/sdb1 /dev/sdb3 /dev/sdc7", "/dev/sdb1 /dev/sdb3 /dev/sdb",
            "/dev/sdb1 /dev/sdb3 /dev/sdb3", "/dev/sdb1 /dev/sdb3 /dev/sdb7 /dev/sdb8", "/dev/sdb1 /dev/sdb3 /dev/sdb7x",
        ] {
            let fx = board(answer);
            fx.svc.execute(fx.svc.prepare_install(&request(json!({}))).unwrap());
            let error = "This tablet's storage could not be set up. The logs on the install stick say more.";
            assert_eq!(fx.finished(), json!({"ok": false, "error": error}), "{answer:?}");
            assert!(!fx.fake.calls().iter().any(|c| c.starts_with("mkfs")), "{answer:?} was formatted");
        }
    }

    #[test]
    fn why_the_machines_own_program_stopped_is_said() {
        let r: Result<()> = CommandRunner.run("sh", &["-c", "echo 'the battery is at 12 %' >&2; exit 1"], None);
        assert_eq!(
            board_step(Step::Partitioning, r).unwrap_err().user,
            "This tablet's storage could not be set up: the battery is at 12 %. The logs on the install stick say more."
        );
    }

    #[test]
    fn a_disk_that_cannot_be_written_is_not_offered() {
        let lsblk = r#"{"blockdevices":[
          {"name":"sda","path":"/dev/sda","type":"disk","size":127607504896,"model":"UFS","ro":false},
          {"name":"sdb","path":"/dev/sdb","type":"disk","size":8388608,"model":"UFS","ro":true},
          {"name":"sdc","path":"/dev/sdc","type":"disk","size":31037849600,"model":"Stick","ro":true,
           "children":[{"name":"sdc3","type":"part","size":1,"label":"PYXIS_W737"}]}]}"#;
        let disks = parse_disks(lsblk, &BTreeMap::new()).unwrap();
        assert_eq!(disks.iter().map(|d| d.path.as_str()).collect::<Vec<_>>(), ["/dev/sda", "/dev/sdc"]);
        assert!(disks[1].boot_medium);
    }

    // ---- what lands in the data partition ---------------------------------

    #[test]
    fn the_account_lands_in_the_etc_overlays_upper_with_the_first_free_uid() {
        let fx = live();
        fx.svc.execute(fx.svc.prepare_install(&request(json!({}))).unwrap());
        assert_eq!(fx.finished()["ok"], true);
        let target = fx.paths().data_mount();
        let upper = target.join("lib/pyxis/etc/upper");
        let read = |f: &str| fs::read_to_string(upper.join(f)).unwrap();

        // The image's lines stay, the new user is appended: uid 1002, not 1000/1001.
        assert_eq!(read("passwd"), format!("{PASSWD}ada:x:1002:1002:Ada Lovelace:/home/ada:/bin/bash\n"));
        let group = read("group");
        assert!(group.ends_with("ada:x:1002:\n"), "{group}");
        for g in USER_GROUPS {
            let line = group.lines().find(|l| l.starts_with(&format!("{g}:"))).unwrap();
            assert!(line.split(':').nth(3).unwrap().split(',').any(|m| m == "ada"), "{line}");
        }
        assert!(group.contains("video:x:44:geckouser,ada\n"), "the existing member stays: {group}");
        assert!(read("gshadow").contains("audio:!::ada\n") && read("gshadow").ends_with("ada:!::\n"));
        let shadow = read("shadow");
        assert!(shadow.starts_with("root:*:"));
        let line = shadow.lines().last().unwrap();
        let fields: Vec<&str> = line.split(':').collect();
        assert_eq!(fields[0], "ada");
        assert!(fields[1].starts_with("$y$") || fields[1].starts_with("$6$"), "{}", fields[1]);
        assert!(crate::services::session::verify_password(fields[1], "correct horse"));
        assert_eq!(fields.len(), 9);
        assert_eq!(fs::metadata(upper.join("shadow")).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(fs::metadata(upper.join("passwd")).unwrap().permissions().mode() & 0o777, 0o644);

        // Locale files.
        assert_eq!(fs::read_link(upper.join("localtime")).unwrap(), Path::new("/usr/share/zoneinfo/Europe/Paris"));
        assert_eq!(read("timezone"), "Europe/Paris\n");
        assert_eq!(read("default/keyboard"), "XKBMODEL=pc105\nXKBLAYOUT=fr\n", "the old layout is replaced, other keys kept");
        assert!(!upper.join("vconsole.conf").exists(), "Debian's tmpfiles relinks vconsole.conf at boot");
        assert_eq!(read("locale.conf"), "LANG=en_US.UTF-8\n");

        // Home and session user.
        let home = target.join("home/ada");
        assert!(home.is_dir());
        assert_eq!(fs::metadata(&home).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(fs::read_to_string(target.join("lib/pyxis/session-user")).unwrap(), "ada\n");
        assert!(!target.join("var").exists(), "the data partition is /var: nothing goes under a var/ inside it");
    }

    #[test]
    fn the_uid_skips_what_is_taken() {
        let passwd = format!("{PASSWD}a:x:1002:1002::/h:/bin/sh\nb:x:1003:5000::/h:/bin/sh\n");
        let group = format!("{GROUP}c:x:1004:\n");
        assert_eq!(first_free_uid(&passwd, &group).unwrap(), 1005);
        assert_eq!(first_free_uid(PASSWD, GROUP).unwrap(), 1002);
        let full: String = (1002..10000).map(|u| format!("u{u}:x:{u}:{u}::/h:/bin/sh\n")).collect();
        assert!(first_free_uid(&full, "").is_err());
    }

    // ---- createAccount ------------------------------------------------------

    fn first_boot_body() -> Value {
        let mut b = request(json!({}));
        b.as_object_mut().unwrap().remove("diskId");
        b.as_object_mut().unwrap().remove("confirm");
        b
    }

    #[test]
    fn create_account_works_at_first_boot_only() {
        for cmdline in ["pyxis.live=1\n", "ro\n"] {
            let fx = fixture(cmdline);
            if cmdline == "ro\n" {
                put(fx.root(), "var/lib/pyxis/session-user", "ada\n");
            }
            let e = fx.svc.create_account(&first_boot_body()).unwrap_err().to_string();
            assert!(e.contains("first boot"), "{e}");
            assert_eq!(fs::read_to_string(fx.root().join("etc/passwd")).unwrap(), PASSWD, "nothing written");
        }

        let fx = fixture("ro quiet\n");
        assert_eq!(fx.svc.mode(), Mode::FirstBoot);
        assert_eq!(fx.svc.create_account(&first_boot_body()).unwrap(), json!({"ok": true, "reboot": true}));
        let etc = fx.root().join("etc");
        assert!(fs::read_to_string(etc.join("passwd")).unwrap().ends_with("ada:x:1002:1002:Ada Lovelace:/home/ada:/bin/bash\n"));
        assert!(fs::read_to_string(etc.join("shadow")).unwrap().contains("\nada:$"));
        assert_eq!(fs::read_to_string(etc.join("default/keyboard")).unwrap(), "XKBMODEL=pc105\nXKBLAYOUT=fr\n");
        assert_eq!(fs::read_link(etc.join("localtime")).unwrap(), Path::new("/usr/share/zoneinfo/Europe/Paris"));
        assert_eq!(fs::read_to_string(fx.root().join("var/lib/pyxis/session-user")).unwrap(), "ada\n");
        assert!(fx.root().join("home/ada").is_dir());
        // No disk was touched, and the mode is now "installed".
        assert!(fx.fake.calls().is_empty());
        assert_eq!(fx.svc.mode(), Mode::Installed);
        // A second account can't take the same name, and a taken one is refused.
        let again = fx.svc.create_account(&first_boot_body());
        assert!(again.is_err());
    }

    #[test]
    fn create_account_validates_like_install() {
        let fx = fixture("ro\n");
        for extra in [
            json!({"account": {"name": "Bad Name", "password": "x"}}),
            json!({"account": {"name": "ada", "password": ""}}),
            json!({"timezone": "Nope/Nope"}),
            json!({"keyboard": "zz"}),
            json!({"language": "xx_XX.UTF-8"}),
        ] {
            let mut b = first_boot_body();
            for (k, v) in extra.as_object().unwrap() {
                b[k] = v.clone();
            }
            assert!(fx.svc.create_account(&b).is_err(), "{extra}");
        }
        assert_eq!(fs::read_to_string(fx.root().join("etc/passwd")).unwrap(), PASSWD);
    }

    // ---- the capability's plumbing ------------------------------------------

    #[test]
    fn the_signal_names_are_the_contracts() {
        assert_eq!(SIGNAL_SETUP_PROGRESS, "SetupProgress");
        assert_eq!(SIGNAL_SETUP_FINISHED, "SetupFinished");
        assert_eq!(SETUP_IFACE, "org.pyxis.setup");
    }
}
