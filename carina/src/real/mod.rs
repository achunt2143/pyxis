//! The backend that does it for real: `bootctl`, `cryptsetup`, `e2fsck`,
//! `journalctl`, `mount`, `sfdisk` and friends, run as root in the recovery
//! system. Every command goes through a [`Runner`] and every path comes from a
//! [`Config`], so the tests drive this against a script and a temp directory.
//!
//! What it touches, from plan §1: the ESP (`PARTLABEL PYXIS-ESP`, UKIs under
//! `EFI/Linux/`), the two root slots (`pyxis_<ver>` / `_empty`), and the data
//! partition (`pyxis-data`, LUKS2 or plain ext4, mounted at `/var` on a
//! running Pyxis). It never writes a root slot except in a reinstall, and a
//! reinstall removes that slot's UKI first so a half-written slot can't boot.

mod auth;
mod media;
mod runner;
mod tree;
mod uki;

use std::{
    fs,
    io::{self},
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::backend::*;
pub use runner::{Output, Runner, ScriptRunner, SystemRunner};

use auth::{hash_is_set, shadow_hash, verify_password, Attempt, Limiter};

pub const ESP_LABEL: &str = "PYXIS-ESP";
pub const DATA_LABEL: &str = "pyxis-data";
/// Kernel command line words the recovery UKI may carry.
pub const CMDLINE_DEV: &str = "pyxis.recovery.dev=1";
pub const CMDLINE_UNSIGNED: &str = "pyxis.recovery.unsigned=1";

/// Where things are. [`Config::system`] is the real machine.
pub struct Config {
    /// `/dev`
    pub dev_dir: PathBuf,
    /// `/sys/class/block`
    pub sys_block: PathBuf,
    pub esp_mount: PathBuf,
    pub data_mount: PathBuf,
    pub root_mount: PathBuf,
    pub usb_mount: PathBuf,
    /// Scratch and the password limiter's state.
    pub run_dir: PathBuf,
    /// Public keyrings (`*.gpg`) that may sign install files.
    pub keyring_dir: PathBuf,
    pub cmdline: String,
    pub default_user: String,
}

impl Config {
    pub fn system() -> Config {
        let run = PathBuf::from("/run/carina");
        Config {
            dev_dir: "/dev".into(),
            sys_block: "/sys/class/block".into(),
            esp_mount: run.join("esp"),
            data_mount: run.join("data"),
            root_mount: run.join("root"),
            usb_mount: run.join("usb"),
            run_dir: run,
            keyring_dir: "/usr/lib/pyxis-recovery/keys".into(),
            cmdline: fs::read_to_string("/proc/cmdline").unwrap_or_default(),
            default_user: "geckouser".into(),
        }
    }

    fn has_flag(&self, flag: &str) -> bool {
        self.cmdline.split_whitespace().any(|w| w == flag)
    }

    fn partlabel(&self, label: &str) -> PathBuf {
        self.dev_dir.join("disk/by-partlabel").join(label)
    }

    fn mapper(&self) -> PathBuf {
        self.dev_dir.join("mapper").join(DATA_LABEL)
    }

    fn limiter_file(&self) -> PathBuf {
        self.run_dir.join("auth-limits.json")
    }

    fn uki_dir(&self) -> PathBuf {
        self.esp_mount.join("EFI/Linux")
    }
}

type Clock = Box<dyn Fn() -> u64 + Send>;
type Shell = Box<dyn FnMut() -> io::Result<ShellEnd> + Send>;

pub struct RealBackend {
    cfg: Config,
    run: Box<dyn Runner>,
    now_ms: Clock,
    shell: Shell,
    /// Mount points we made, in order, so cleanup can undo them backwards.
    mounts: Vec<PathBuf>,
    esp_rw: bool,
    /// We opened the LUKS volume (or found it open): close it on the way out.
    opened_luks: bool,
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap_or("")
}

impl RealBackend {
    pub fn new(cfg: Config) -> Self {
        Self::with_parts(cfg, Box::new(SystemRunner), Box::new(now_ms), Box::new(bash_shell))
    }

    pub fn with_parts(cfg: Config, run: Box<dyn Runner>, now_ms: Clock, shell: Shell) -> Self {
        RealBackend { cfg, run, now_ms, shell, mounts: Vec::new(), esp_rw: false, opened_luks: false }
    }

    /// Replaces how the root shell is run (the UI hands the console over).
    pub fn set_shell(&mut self, shell: Shell) {
        self.shell = shell;
    }

    // ---- commands ---------------------------------------------------

    fn cmd(&mut self, prog: &str, args: &[&str]) -> Result<Output> {
        self.run
            .run(prog, args, None)
            .map_err(|e| Error::failed(format!("Could not run {prog}: {e}")))
    }

    /// Like `cmd` but a non-zero exit is a failure.
    fn must(&mut self, prog: &str, args: &[&str]) -> Result<Output> {
        let out = self.cmd(prog, args)?;
        if out.ok() {
            Ok(out)
        } else {
            Err(Error::failed(format!("{prog} failed: {}", out.last_line())))
        }
    }

    // ---- mounts -----------------------------------------------------

    fn mount(&mut self, dev: &Path, target: &Path, opts: &str) -> Result<()> {
        if self.mounts.iter().any(|m| m == target) {
            return Ok(());
        }
        fs::create_dir_all(target).map_err(|e| Error::failed(format!("Could not make {}: {e}", target.display())))?;
        self.must("mount", &["-o", opts, s(dev), s(target)])?;
        self.mounts.push(target.to_path_buf());
        Ok(())
    }

    fn umount(&mut self, target: &Path) -> Result<()> {
        if !self.mounts.iter().any(|m| m == target) {
            return Ok(());
        }
        self.must("umount", &[s(target)])?;
        self.mounts.retain(|m| m != target);
        if target == self.cfg.esp_mount {
            self.esp_rw = false;
        }
        Ok(())
    }

    /// Unmounts everything we mounted and closes the LUKS volume we opened.
    /// Best effort: it runs on the way to a reboot.
    fn cleanup(&mut self) {
        let _ = self.cmd("sync", &[]);
        for m in self.mounts.clone().into_iter().rev() {
            let _ = self.umount(&m);
        }
        if self.opened_luks {
            let _ = self.cmd("cryptsetup", &["close", DATA_LABEL]);
            self.opened_luks = false;
        }
    }

    fn mount_esp(&mut self, write: bool) -> Result<()> {
        let dev = self.cfg.partlabel(ESP_LABEL);
        if !dev.exists() {
            return Err(Error::failed("The boot disk's system partition was not found."));
        }
        let esp = self.cfg.esp_mount.clone();
        self.mount(&dev, &esp, "ro")?;
        if write && !self.esp_rw {
            self.must("mount", &["-o", "remount,rw", s(&esp)])?;
            self.esp_rw = true;
        }
        Ok(())
    }

    /// The device holding the files' filesystem, if it can be read now.
    fn data_device(&mut self) -> Result<PathBuf> {
        match self.data_state()? {
            DataState::Missing => Err(Error::failed("No disk with your files on it was found.")),
            DataState::Locked => Err(Error::refused("Your files are locked. Unlock them first.")),
            DataState::Open => {
                let part = self.cfg.partlabel(DATA_LABEL);
                let mapper = self.cfg.mapper();
                Ok(if self.is_luks(&part)? { mapper } else { part })
            }
        }
    }

    fn is_luks(&mut self, part: &Path) -> Result<bool> {
        Ok(self.cmd("cryptsetup", &["isLuks", s(part)])?.ok())
    }

    fn mount_data(&mut self, write: bool) -> Result<PathBuf> {
        let dev = self.data_device()?;
        let target = self.cfg.data_mount.clone();
        self.mount(&dev, &target, if write { "rw" } else { "ro" })?;
        Ok(target)
    }

    fn now_secs(&self) -> u64 {
        (self.now_ms)() / 1000
    }

    // ---- accounts ---------------------------------------------------

    /// The session user's name: what the installer wrote, else the default.
    fn session_user(&mut self, data: Option<&Path>) -> String {
        data.and_then(|d| fs::read_to_string(d.join("lib/pyxis/session-user")).ok())
            .and_then(|t| t.lines().next().map(|l| l.trim().to_string()))
            .filter(|n| valid_user(n))
            .unwrap_or_else(|| self.cfg.default_user.clone())
    }

    /// The user's shadow field: the writable `/etc` overlay's `shadow` if it
    /// has one (it replaces the image's, wholesale), else the image's.
    fn user_hash(&mut self, data: Option<&Path>, user: &str) -> Result<Option<String>> {
        if let Some(d) = data {
            let upper = d.join("lib/pyxis/etc/upper/shadow");
            if fs::symlink_metadata(&upper).map(|m| m.is_file()).unwrap_or(false) {
                let text = fs::read_to_string(&upper)
                    .map_err(|e| Error::failed(format!("Could not read the account list: {e}")))?;
                return Ok(shadow_hash(&text, user).map(str::to_string));
            }
        }
        let root = self.mount_default_root()?;
        let text = fs::read_to_string(root.join("etc/shadow"))
            .map_err(|e| Error::failed(format!("Could not read the account list: {e}")))?;
        Ok(shadow_hash(&text, user).map(str::to_string))
    }

    fn mount_default_root(&mut self) -> Result<PathBuf> {
        let slots = self.slots()?;
        let slot = slots
            .iter()
            .find(|s| s.is_default)
            .or_else(|| slots.first())
            .ok_or_else(|| Error::failed("No copy of Pyxis was found to read the accounts from."))?;
        let dev = self.cfg.partlabel(&format!("pyxis_{}", slot.version));
        let target = self.cfg.root_mount.clone();
        self.mount(&dev, &target, "ro")?;
        Ok(target)
    }

    /// Opens the data for reading accounts, if it can be (plain or already
    /// unlocked). `None` when it is missing; callers handle `Locked` earlier.
    fn data_for_accounts(&mut self) -> Result<Option<PathBuf>> {
        match self.data_state()? {
            DataState::Open => Ok(Some(self.mount_data(false)?)),
            DataState::Missing | DataState::Locked => Ok(None),
        }
    }

    // ---- image helpers ----------------------------------------------

    fn root_parts(&self) -> Vec<uki::RootPart> {
        let dir = self.cfg.dev_dir.join("disk/by-partlabel");
        let mut parts: Vec<_> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let label = e.file_name().to_string_lossy().into_owned();
                (label.starts_with("pyxis_") || label == "_empty")
                    .then(|| uki::RootPart { path: e.path().to_string_lossy().into_owned(), label })
            })
            .collect();
        parts.sort_by(|a, b| a.label.cmp(&b.label));
        parts
    }

    /// `(disk device, partition number)` for a partition device path.
    fn disk_and_number(&mut self, part: &str) -> Result<(String, String)> {
        let real = fs::canonicalize(part).map_err(|e| Error::failed(format!("{part}: {e}")))?;
        let name = real.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        let num = fs::read_to_string(self.cfg.sys_block.join(&name).join("partition"))
            .map_err(|e| Error::failed(format!("Could not find which partition {name} is: {e}")))?;
        let disk = self.must("lsblk", &["-no", "PKNAME", s(&real)])?.stdout.trim().to_string();
        if disk.is_empty() {
            return Err(Error::failed(format!("Could not find the disk {name} is on.")));
        }
        Ok((self.cfg.dev_dir.join(disk).to_string_lossy().into_owned(), num.trim().to_string()))
    }

    /// Checks the install files' list, signature and checksums.
    fn verify_install(&mut self, found: &media::Found, warnings: &mut Vec<String>) -> Result<()> {
        let sums = fs::read_to_string(&found.sums)
            .map_err(|e| Error::failed(format!("Could not read SHA256SUMS: {e}")))?;
        let root_name = format!("pyxis_{}.root.raw.xz", found.version);
        let efi_name = format!("pyxis_{}.efi", found.version);
        let listed = media::sums_for(&sums, &[&root_name, &efi_name])
            .ok_or_else(|| Error::refused("The install files are not listed in the drive's checksum list."))?;

        let keyrings: Vec<String> = fs::read_dir(&self.cfg.keyring_dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "gpg"))
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let unsigned_ok = self.cfg.has_flag(CMDLINE_UNSIGNED);
        match (&found.sums_sig, keyrings.is_empty(), unsigned_ok) {
            (Some(sig), false, _) => {
                let mut args: Vec<&str> = vec!["--no-default-keyring"];
                for k in &keyrings {
                    args.extend(["--keyring", k]);
                }
                args.extend([s(sig), s(&found.sums)]);
                if !self.cmd("gpgv", &args)?.ok() {
                    return Err(Error::refused("The install files are not signed by Pyxis."));
                }
            }
            (Some(_), true, true) => warnings.push("No key was available to check the signature (test image).".into()),
            (Some(_), true, false) => {
                return Err(Error::refused("This recovery system has no key to check install files with."))
            }
            (None, _, true) => warnings.push("The install files are not signed (test image).".into()),
            (None, _, false) => return Err(Error::refused("The install files are not signed.")),
        }

        // The hashes, as absolute paths so sha256sum needs no working dir.
        let abs: String = listed
            .lines()
            .filter_map(|l| {
                let (hash, name) = l.split_once(char::is_whitespace)?;
                let name = name.trim_start().trim_start_matches('*');
                Some(format!("{hash}  {}\n", found.dir.join(name).display()))
            })
            .collect();
        fs::create_dir_all(&self.cfg.run_dir).map_err(|e| Error::failed(format!("{e}")))?;
        let list = self.cfg.run_dir.join("install.sums");
        fs::write(&list, abs).map_err(|e| Error::failed(format!("{e}")))?;
        let out = self.cmd("sha256sum", &["--check", "--quiet", s(&list)])?;
        let _ = fs::remove_file(&list);
        if !out.ok() {
            return Err(Error::refused("The install files are damaged (their checksums do not match)."));
        }
        Ok(())
    }

    fn do_reinstall(&mut self, found: &media::Found, report: Report, warnings: &mut Vec<String>) -> Result<Vec<String>> {
        report(Progress::new("Checking the install files", Some(0.05)));
        self.verify_install(found, warnings)?;

        let slots = self.slots()?;
        let parts = self.root_parts();
        let target = uki::choose_target(&parts, &slots)
            .cloned()
            .ok_or_else(|| Error::failed("No place to install Pyxis was found on this disk."))?;

        self.mount_esp(true)?;
        let uki_dir = self.cfg.uki_dir();
        fs::create_dir_all(&uki_dir).map_err(|e| Error::failed(format!("{e}")))?;
        // The slot's old UKI goes first: a slot being overwritten must not boot.
        if let Some(v) = target.version() {
            for slot in slots.iter().filter(|sl| sl.version == v) {
                let _ = fs::remove_file(uki_dir.join(&slot.file));
            }
        }

        report(Progress::new("Writing Pyxis (this takes a few minutes)", Some(0.15)));
        let script = r#"set -o pipefail; xz -dc -- "$1" | dd of="$2" bs=4M conv=fsync status=none"#;
        let out = self.cmd("bash", &["-c", script, "bash", s(&found.root_image), &target.path])?;
        if !out.ok() {
            return Err(Error::failed(format!("Writing the image failed: {}", out.last_line())));
        }

        report(Progress::new("Labelling the new copy", Some(0.85)));
        let (disk, num) = self.disk_and_number(&target.path)?;
        let label = format!("pyxis_{}", found.version);
        self.must("sfdisk", &["--part-label", &disk, &num, &label])?;
        let _ = self.cmd("udevadm", &["settle"]);

        report(Progress::new("Adding it to the boot menu", Some(0.92)));
        let entry = format!("pyxis_{}+3.efi", found.version);
        let part_file = uki_dir.join(format!("{entry}.part"));
        fs::copy(&found.uki, &part_file).map_err(|e| Error::failed(format!("Could not copy the boot image: {e}")))?;
        fs::rename(&part_file, uki_dir.join(&entry)).map_err(|e| Error::failed(format!("{e}")))?;
        let _ = self.cmd("sync", &[]);
        // Next restart goes to the new copy even if an older one sorts first.
        let esp = self.cfg.esp_mount.clone();
        // The entry's id has no boot counter (systemd-boot strips it).
        let id = format!("pyxis_{}.efi", found.version);
        let _ = self.cmd("bootctl", &[&format!("--esp-path={}", esp.display()), "set-oneshot", &id]);

        Ok(vec![
            format!("Pyxis {} was written to the copy that did not start.", found.version),
            "Your files were not touched.".into(),
        ])
    }
}

fn valid_user(n: &str) -> bool {
    let mut c = n.chars();
    n.len() <= 32
        && c.next().is_some_and(|f| f.is_ascii_lowercase() || f == '_')
        && c.all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == '_' || x == '-')
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// A root shell on this process's own console. It gets its own session with
/// the console as its controlling terminal, so job control and Ctrl-C work
/// even when the console is a serial port (not carina's own).
pub fn bash_shell() -> io::Result<ShellEnd> {
    use std::os::unix::process::CommandExt;

    eprintln!("\nPyxis Recovery: a root shell. Your files, once unlocked, are under /run/carina/data.");
    eprintln!("Type exit to go back to the menu.\n");
    let mut cmd = Command::new("/bin/bash");
    cmd.arg("--login")
        .env("HOME", "/root")
        .env("PS1", "(recovery) \\w # ")
        .env("TERM", std::env::var("TERM").unwrap_or_else(|_| "linux".into()));
    // SAFETY: only async-signal-safe calls (setsid, ioctl) between fork and
    // exec; a failure of either is not fatal (the shell just has no job control).
    unsafe {
        cmd.pre_exec(|| {
            if libc::isatty(0) == 1 && libc::setsid() != -1 {
                libc::ioctl(0, libc::TIOCSCTTY, 1);
            }
            Ok(())
        });
    }
    cmd.status().map(|_| ShellEnd::Returned)
}

impl Backend for RealBackend {
    fn slots(&mut self) -> Result<Vec<Slot>> {
        self.mount_esp(false)?;
        let names: Vec<String> = match fs::read_dir(self.cfg.uki_dir()) {
            Ok(rd) => rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => vec![],
            Err(e) => return Err(Error::failed(format!("Could not read the boot partition: {e}"))),
        };
        Ok(uki::slots_from_names(names.iter().map(String::as_str)))
    }

    fn data_state(&mut self) -> Result<DataState> {
        let part = self.cfg.partlabel(DATA_LABEL);
        if !part.exists() {
            return Ok(DataState::Missing);
        }
        if self.is_luks(&part)? {
            if self.cfg.mapper().exists() {
                Ok(DataState::Open)
            } else {
                Ok(DataState::Locked)
            }
        } else {
            Ok(DataState::Open)
        }
    }

    fn unlock_data(&mut self, passphrase: &str) -> Result<()> {
        let part = self.cfg.partlabel(DATA_LABEL);
        if !part.exists() {
            return Err(Error::failed("No disk with your files on it was found."));
        }
        // The passphrase on stdin, no trailing newline: `--key-file=-` takes
        // every byte, newline included, as part of the key.
        let out = self
            .run
            .run(
                "cryptsetup",
                &["open", "--type", "luks2", "--key-file=-", s(&part), DATA_LABEL],
                Some(passphrase.as_bytes()),
            )
            .map_err(|e| Error::failed(format!("Could not run cryptsetup: {e}")))?;
        match out.status {
            0 => {
                self.opened_luks = true;
                Ok(())
            }
            // cryptsetup: 2 = no key available with this passphrase.
            2 => Err(Error::refused("That passphrase did not unlock your files.")),
            _ => Err(Error::failed(format!("cryptsetup failed: {}", out.last_line()))),
        }
    }

    fn auth_mode(&mut self) -> Result<AuthMode> {
        if self.cfg.has_flag(CMDLINE_DEV) {
            return Ok(AuthMode::Dev);
        }
        if self.data_state()? == DataState::Locked {
            return Ok(AuthMode::Locked);
        }
        let data = self.data_for_accounts()?;
        let user = self.session_user(data.as_deref());
        let set = self.user_hash(data.as_deref(), &user)?.is_some_and(|h| hash_is_set(&h));
        Ok(if set { AuthMode::Password { user } } else { AuthMode::NoPassword { user } })
    }

    fn boot_slot(&mut self, entry_id: &str) -> Result<()> {
        self.mount_esp(false)?;
        let esp = self.cfg.esp_mount.clone();
        self.must("bootctl", &[&format!("--esp-path={}", esp.display()), "set-oneshot", entry_id])?;
        self.cleanup();
        self.must("systemctl", &["reboot"])?;
        Ok(())
    }

    fn reset_keep_files(&mut self, report: Report) -> Result<Summary> {
        let data = self.mount_data(true)?;
        let counts = tree::reset_state(&data, |text, f| report(Progress::new(text, Some(f))));
        let _ = self.cmd("sync", &[]);
        let _ = self.umount(&data);
        let counts = counts?;
        Ok(Summary {
            lines: vec![
                format!(
                    "Removed {} account and setting files and {} other items of Pyxis's own state.",
                    counts.etc_files, counts.state_entries
                ),
                "Your files and your apps' data were kept.".into(),
            ],
        })
    }

    fn erase_everything(&mut self, report: Report) -> Result<Summary> {
        let part = self.cfg.partlabel(DATA_LABEL);
        if !part.exists() {
            return Err(Error::failed("No disk with your files on it was found."));
        }
        report(Progress::new("Closing your files", Some(0.1)));
        let data = self.cfg.data_mount.clone();
        self.umount(&data)?;
        let luks = self.is_luks(&part)?;
        if self.cfg.mapper().exists() {
            self.must("cryptsetup", &["close", DATA_LABEL])?;
            self.opened_luks = false;
        }
        if luks {
            report(Progress::new("Destroying the encryption key", Some(0.3)));
            self.must("cryptsetup", &["erase", "--batch-mode", s(&part)])?;
        }
        report(Progress::new("Wiping the disk", Some(0.5)));
        self.must("wipefs", &["--all", "--force", s(&part)])?;
        // Tells an SSD the blocks are free; not every disk can, which is fine.
        let _ = self.cmd("blkdiscard", &["--force", s(&part)]);
        report(Progress::new("Making a new, empty disk", Some(0.8)));
        self.must("mkfs.ext4", &["-F", "-q", "-L", DATA_LABEL, s(&part)])?;
        Ok(Summary {
            lines: vec![if luks {
                "The encryption key was destroyed and the disk is empty.".into()
            } else {
                "The disk is empty.".into()
            }],
        })
    }

    fn fsck_data(&mut self, report: Report) -> Result<FsckReport> {
        let dev = self.data_device()?;
        let data = self.cfg.data_mount.clone();
        self.umount(&data)?;
        report(Progress::new("Checking your files' disk", None));
        let out = self.cmd("e2fsck", &["-f", "-y", s(&dev)])?;
        let summary = out.stdout.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_string();
        // e2fsck's exit code is a bit set: 1 fixed, 2 fixed and a restart is
        // needed, 4 problems left, 8 and up could not run properly.
        let code = out.status;
        if code < 0 || code & !7 != 0 {
            return Err(Error::failed(format!("e2fsck could not check the disk: {}", out.last_line())));
        }
        let outcome = if code & 4 != 0 {
            FsckOutcome::Damaged
        } else if code & 3 != 0 {
            FsckOutcome::Repaired
        } else {
            FsckOutcome::Clean
        };
        let mut detail = summary;
        if code & 2 != 0 {
            detail.push_str(" Restart before using the disk.");
        }
        Ok(FsckReport { outcome, detail })
    }

    fn usb_devices(&mut self) -> Result<Vec<UsbDevice>> {
        let out = self.must(
            "lsblk",
            &["--json", "--bytes", "--paths", "-o", "PATH,TYPE,RM,HOTPLUG,TRAN,FSTYPE,LABEL,MODEL,SIZE"],
        )?;
        Ok(media::parse_usb_devices(&out.stdout))
    }

    fn copy_files_to_usb(&mut self, dev: &UsbDevice, report: Report) -> Result<Summary> {
        let data = self.mount_data(false)?;
        let sources: Vec<(&str, PathBuf)> = [("home", data.join("home")), ("app-data", data.join("lib/pyxis/data"))]
            .into_iter()
            .filter(|(_, p)| fs::symlink_metadata(p).map(|m| m.is_dir()).unwrap_or(false))
            .collect();
        if sources.is_empty() {
            return Err(Error::refused("There are no files to copy."));
        }

        report(Progress::new("Measuring your files", Some(0.05)));
        let mut need = 0u64;
        for (_, p) in &sources {
            let out = self.must("du", &["-sb", s(p)])?;
            need += out.stdout.split_whitespace().next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0);
        }

        let usb = self.cfg.usb_mount.clone();
        self.mount(Path::new(&dev.path), &usb, "rw")?;
        let result = self.copy_to_mounted(dev, &usb, &sources, need, report);
        // Always let go of the drive, even after a failure.
        let _ = self.cmd("sync", &[]);
        let _ = self.umount(&usb);
        result
    }

    fn find_install_image(&mut self, dev: &UsbDevice) -> Result<InstallImage> {
        let usb = self.cfg.usb_mount.clone();
        self.mount(Path::new(&dev.path), &usb, "ro")?;
        let found = media::find_install_files(&usb);
        let _ = self.umount(&usb);
        found
            .map(|f| InstallImage { version: f.version, size_bytes: f.root_size })
            .ok_or_else(|| Error::refused("No Pyxis install files were found on this drive."))
    }

    fn reinstall_from_usb(&mut self, dev: &UsbDevice, report: Report) -> Result<Summary> {
        let usb = self.cfg.usb_mount.clone();
        self.mount(Path::new(&dev.path), &usb, "ro")?;
        let mut warnings = Vec::new();
        let result = match media::find_install_files(&usb) {
            Some(found) => self.do_reinstall(&found, report, &mut warnings),
            None => Err(Error::refused("No Pyxis install files were found on this drive.")),
        };
        let _ = self.umount(&usb);
        let esp = self.cfg.esp_mount.clone();
        let _ = self.umount(&esp);
        let mut lines = result?;
        lines.extend(warnings);
        Ok(Summary { lines })
    }

    fn boot_logs(&mut self, source: LogSource, max_lines: usize) -> Result<Vec<String>> {
        let n = max_lines.to_string();
        let out = match source {
            LogSource::Recovery => self.must("journalctl", &["--no-pager", "-b", "0", "-n", &n, "-o", "short-precise"])?,
            LogSource::LastBoot | LogSource::PreviousBoot => {
                let data = self.mount_data(false)?;
                let dir = data.join("log/journal");
                if !dir.is_dir() {
                    return Err(Error::refused("Pyxis did not save logs from earlier starts on this disk."));
                }
                // In a journal directory, boot -1 is the one before the newest
                // and 0 the newest, whichever boot this recovery is.
                let boot = if source == LogSource::LastBoot { "0" } else { "-1" };
                let out = self.cmd(
                    "journalctl",
                    &["--no-pager", "--directory", s(&dir), "-b", boot, "-n", &n, "-o", "short-precise"],
                )?;
                if !out.ok() {
                    return Err(Error::failed(format!("journalctl failed: {}", out.last_line())));
                }
                out
            }
        };
        Ok(out.stdout.lines().map(str::to_string).collect())
    }

    fn check_password(&mut self, password: &str) -> Result<PasswordCheck> {
        if self.cfg.has_flag(CMDLINE_DEV) {
            return Ok(PasswordCheck::Granted);
        }
        let data = self.data_for_accounts()?;
        let user = self.session_user(data.as_deref());
        let hash = match self.user_hash(data.as_deref(), &user)? {
            Some(h) if hash_is_set(&h) => h,
            _ => return Err(Error::refused(format!("{user} has no password."))),
        };
        let file = self.cfg.limiter_file();
        let mut limiter = Limiter::load(&file);
        let attempt = limiter.attempt((self.now_ms)(), || verify_password(&hash, password));
        limiter.save(&file);
        Ok(match attempt {
            Attempt::Passed => PasswordCheck::Granted,
            Attempt::Wrong { attempts_left } => PasswordCheck::Wrong { attempts_left },
            Attempt::Wait { seconds } => PasswordCheck::Wait { seconds },
        })
    }

    fn root_shell(&mut self) -> Result<ShellEnd> {
        // Give the shell the files if they are readable: where else would a
        // person using a shell here be going?
        if let Ok(DataState::Open) = self.data_state() {
            let _ = self.mount_data(true);
        }
        (self.shell)().map_err(|e| Error::failed(format!("Could not start a shell: {e}")))
    }

    fn reboot(&mut self) -> Result<()> {
        self.cleanup();
        self.must("systemctl", &["reboot"]).map(|_| ())
    }

    fn power_off(&mut self) -> Result<()> {
        self.cleanup();
        self.must("systemctl", &["poweroff"]).map(|_| ())
    }
}

impl RealBackend {
    fn copy_to_mounted(
        &mut self,
        dev: &UsbDevice,
        usb: &Path,
        sources: &[(&str, PathBuf)],
        need: u64,
        report: Report,
    ) -> Result<Summary> {
        let out = self.must("df", &["-B1", "--output=avail", s(usb)])?;
        let free: u64 = out.stdout.lines().nth(1).and_then(|l| l.trim().parse().ok()).unwrap_or(0);
        // A little slack for directory entries.
        if free < need + need / 50 + 8 * 1024 * 1024 {
            return Err(Error::refused(format!(
                "The drive has {} free; your files need {}.",
                human_size(free),
                human_size(need)
            )));
        }
        let name = tree::backup_dir_name(self.now_secs(), |n| usb.join(n).exists());
        let dest = usb.join(&name);
        fs::create_dir_all(&dest).map_err(|e| Error::failed(format!("Could not make the folder on the drive: {e}")))?;

        let ownership = media::keeps_ownership(&dev.fs);
        let mut notes = Vec::new();
        for (i, (label, src)) in sources.iter().enumerate() {
            report(Progress::new(
                format!("Copying {label}"),
                Some(0.1 + 0.8 * i as f32 / sources.len() as f32),
            ));
            let to = dest.join(label);
            let args: Vec<&str> = if ownership {
                vec!["-a", "--", s(src), s(&to)]
            } else {
                vec!["-r", "--no-dereference", "--no-preserve=all", "--", s(src), s(&to)]
            };
            let out = self.cmd("cp", &args)?;
            if !out.ok() {
                // A drive that can't hold links: cp copies everything else and
                // exits 1 with only that complaint.
                let only_links = out
                    .stderr
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .all(|l| l.contains("cannot create symbolic link"));
                if !ownership && only_links {
                    notes.push(format!("Some links in {label} could not be copied to a drive of this type."));
                } else {
                    return Err(Error::failed(format!("Copying {label} failed: {}", out.last_line())));
                }
            }
        }
        report(Progress::new("Finishing", Some(0.95)));
        let mut lines = vec![
            format!("Copied {} to {}, in the folder {name}.", human_size(need), dev.name),
            "It is safe to unplug the drive now.".into(),
        ];
        lines.extend(notes);
        Ok(Summary { lines })
    }
}

#[cfg(test)]
mod tests;
