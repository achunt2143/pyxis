//! `RealBackend` against a scripted runner and a temp directory standing in
//! for `/dev`, the mounts and the disks. What these pin down is *which
//! commands run, in what order, and what must not run*: erase never opens the
//! volume, a reinstall verifies before it writes, a failed step stops the
//! rest, a reboot unmounts first.

use std::{
    fs,
    io,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};

use super::*;
use auth::hash_for_tests;

struct Shared(Arc<Mutex<ScriptRunner>>);

impl Runner for Shared {
    fn run(&mut self, prog: &str, args: &[&str], stdin: Option<&[u8]>) -> io::Result<Output> {
        self.0.lock().unwrap().run(prog, args, stdin)
    }
}

struct Rig {
    dir: tempfile::TempDir,
    be: RealBackend,
    script: Arc<Mutex<ScriptRunner>>,
    now: Arc<AtomicU64>,
    shell_runs: Arc<AtomicU64>,
}

impl Rig {
    fn new(cmdline: &str) -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        for d in ["dev/disk/by-partlabel", "dev/mapper", "sys", "keys", "run"] {
            fs::create_dir_all(r.join(d)).unwrap();
        }
        let cfg = Config {
            dev_dir: r.join("dev"),
            sys_block: r.join("sys"),
            esp_mount: r.join("run/esp"),
            data_mount: r.join("run/data"),
            root_mount: r.join("run/root"),
            usb_mount: r.join("run/usb"),
            run_dir: r.join("run"),
            keyring_dir: r.join("keys"),
            cmdline: cmdline.to_string(),
            default_user: "geckouser".into(),
        };
        let script = Arc::new(Mutex::new(ScriptRunner::new()));
        // Most tests want a plain (not LUKS) data partition.
        script.lock().unwrap().when_fails("cryptsetup isLuks", 1, "");
        // 2026-12-05 12:00 UTC.
        let now = Arc::new(AtomicU64::new((20_792 * 86_400 + 43_200) * 1000));
        let n = now.clone();
        let shell_runs = Arc::new(AtomicU64::new(0));
        let sr = shell_runs.clone();
        let be = RealBackend::with_parts(
            cfg,
            Box::new(Shared(script.clone())),
            Box::new(move || n.load(Ordering::SeqCst)),
            Box::new(move || {
                sr.fetch_add(1, Ordering::SeqCst);
                Ok(ShellEnd::Returned)
            }),
        );
        Rig { dir, be, script, now, shell_runs }
    }

    fn p(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }

    fn touch(&self, rel: &str, content: &str) -> PathBuf {
        let p = self.p(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, content).unwrap();
        p
    }

    fn partition(&self, label: &str) {
        self.touch(&format!("dev/disk/by-partlabel/{label}"), "");
    }

    fn ran(&self, prefix: &str) -> bool {
        self.script.lock().unwrap().ran(prefix)
    }

    fn pos(&self, prefix: &str) -> Option<usize> {
        self.script.lock().unwrap().position(prefix)
    }

    fn log(&self) -> Vec<String> {
        self.script.lock().unwrap().log.clone()
    }

    fn when_fails(&self, prefix: &str, status: i32, stderr: &str) {
        self.script.lock().unwrap().when_fails(prefix, status, stderr);
    }

    fn when_stdout(&self, prefix: &str, out: &str) {
        self.script.lock().unwrap().when_stdout(prefix, out);
    }

    fn stdin_of(&self, prefix: &str) -> Option<Vec<u8>> {
        let s = self.script.lock().unwrap();
        let i = s.position(prefix)?;
        s.stdin[i].clone()
    }
}

fn no_report() -> impl FnMut(Progress) {
    |_| {}
}

fn usb(path: &str, fs: &str) -> UsbDevice {
    UsbDevice { path: path.into(), name: "BACKUP".into(), size_bytes: 32_000_000_000, fs: fs.into() }
}

// ------------------------------------------------------------------ slots

#[test]
fn slots_come_from_the_ukis_on_the_esp_mounted_read_only() {
    let mut r = Rig::new("");
    r.partition(ESP_LABEL);
    r.touch("run/esp/EFI/Linux/pyxis_0.7.0.efi", "");
    r.touch("run/esp/EFI/Linux/pyxis_0.7.1+0-3.efi", "");
    r.touch("run/esp/EFI/Linux/pyxis-recovery.efi", "");
    let slots = r.be.slots().unwrap();
    assert_eq!(slots.iter().map(|s| s.version.as_str()).collect::<Vec<_>>(), ["0.7.1", "0.7.0"]);
    assert!(slots[0].bad && slots[1].is_default);
    let mount = r.log().into_iter().find(|l| l.starts_with("mount")).unwrap();
    assert!(mount.contains("-o ro") && mount.ends_with("run/esp"), "{mount}");
    // A second call doesn't mount again.
    r.be.slots().unwrap();
    assert_eq!(r.log().iter().filter(|l| l.starts_with("mount")).count(), 1);
}

#[test]
fn a_missing_esp_is_an_error_not_an_empty_list() {
    let mut r = Rig::new("");
    assert!(matches!(r.be.slots(), Err(Error::Failed(_))));
}

// ------------------------------------------------------------------- boot

#[test]
fn booting_another_slot_sets_oneshot_then_unmounts_then_reboots() {
    let mut r = Rig::new("");
    r.partition(ESP_LABEL);
    r.be.boot_slot("pyxis_0.7.0.efi").unwrap();
    let oneshot = r.pos("bootctl --esp-path=").unwrap();
    let umount = r.pos("umount").unwrap();
    let reboot = r.pos("systemctl reboot").unwrap();
    assert!(oneshot < umount && umount < reboot, "{:?}", r.log());
    assert!(r.log()[oneshot].ends_with("set-oneshot pyxis_0.7.0.efi"));
}

#[test]
fn if_the_oneshot_cannot_be_set_the_machine_does_not_reboot() {
    let mut r = Rig::new("");
    r.partition(ESP_LABEL);
    r.when_fails("bootctl", 1, "Failed to set EFI variable: Read-only file system");
    let e = r.be.boot_slot("pyxis_0.7.0.efi").unwrap_err();
    assert!(e.message().contains("Read-only"), "{e}");
    assert!(!r.ran("systemctl reboot"));
}

// ------------------------------------------------------------------- data

#[test]
fn data_state_tells_missing_locked_and_open_apart() {
    let mut r = Rig::new("");
    assert_eq!(r.be.data_state().unwrap(), DataState::Missing);

    r.partition(DATA_LABEL);
    assert_eq!(r.be.data_state().unwrap(), DataState::Open, "plain ext4");

    r.script.lock().unwrap().rules_clear();
    r.when_stdout("cryptsetup isLuks", "");
    assert_eq!(r.be.data_state().unwrap(), DataState::Locked);
    r.touch("dev/mapper/pyxis-data", "");
    assert_eq!(r.be.data_state().unwrap(), DataState::Open, "already unlocked");
}

#[test]
fn the_passphrase_goes_to_cryptsetup_on_stdin_without_a_newline() {
    let mut r = Rig::new("");
    r.partition(DATA_LABEL);
    r.be.unlock_data("correct horse").unwrap();
    assert_eq!(r.stdin_of("cryptsetup open").unwrap(), b"correct horse");
    let line = r.log().into_iter().find(|l| l.starts_with("cryptsetup open")).unwrap();
    assert!(line.contains("--key-file=-") && line.ends_with("pyxis-data"), "{line}");
    // The passphrase must never appear on a command line.
    assert!(!r.log().iter().any(|l| l.contains("correct horse")));
}

#[test]
fn a_wrong_passphrase_is_refused_and_another_failure_is_a_failure() {
    let mut r = Rig::new("");
    r.partition(DATA_LABEL);
    r.when_fails("cryptsetup open", 2, "No key available with this passphrase.");
    assert!(matches!(r.be.unlock_data("x"), Err(Error::Refused(_))));
    r.script.lock().unwrap().rules_clear();
    r.when_fails("cryptsetup open", 1, "Device is in use");
    assert!(matches!(r.be.unlock_data("x"), Err(Error::Failed(_))));
}

#[test]
fn what_we_unlocked_is_closed_on_the_way_out() {
    let mut r = Rig::new("");
    r.partition(DATA_LABEL);
    r.be.unlock_data("pw").unwrap();
    r.be.reboot().unwrap();
    assert!(r.pos("cryptsetup close pyxis-data").unwrap() < r.pos("systemctl reboot").unwrap());
}

// ------------------------------------------------------------------ erase

#[test]
fn erase_on_a_plain_disk_wipes_and_makes_a_new_ext4_with_the_label() {
    let mut r = Rig::new("");
    r.partition(DATA_LABEL);
    let sum = r.be.erase_everything(&mut no_report()).unwrap();
    assert_eq!(sum.lines, ["The disk is empty."]);
    let log = r.log();
    let wipe = r.pos("wipefs --all --force").unwrap();
    let mkfs = r.pos("mkfs.ext4 -F -q -L pyxis-data").unwrap();
    assert!(wipe < mkfs);
    assert!(!log.iter().any(|l| l.starts_with("cryptsetup erase") || l.starts_with("cryptsetup open")));
}

#[test]
fn erase_on_a_locked_volume_destroys_the_key_and_never_asks_for_it() {
    let mut r = Rig::new("");
    r.partition(DATA_LABEL);
    r.script.lock().unwrap().rules_clear();
    r.when_stdout("cryptsetup isLuks", ""); // is LUKS, and not open (no mapper)
    r.be.erase_everything(&mut no_report()).unwrap();
    let erase = r.pos("cryptsetup erase --batch-mode").unwrap();
    let wipe = r.pos("wipefs").unwrap();
    let mkfs = r.pos("mkfs.ext4").unwrap();
    assert!(erase < wipe && wipe < mkfs, "{:?}", r.log());
    assert!(!r.ran("cryptsetup open"));
}

#[test]
fn erase_closes_an_open_volume_before_touching_the_disk() {
    let mut r = Rig::new("");
    r.partition(DATA_LABEL);
    r.touch("dev/mapper/pyxis-data", "");
    r.script.lock().unwrap().rules_clear();
    r.when_stdout("cryptsetup isLuks", "");
    r.be.erase_everything(&mut no_report()).unwrap();
    assert!(r.pos("cryptsetup close").unwrap() < r.pos("cryptsetup erase").unwrap());
}

#[test]
fn erase_stops_at_the_first_failed_step() {
    let mut r = Rig::new("");
    r.partition(DATA_LABEL);
    r.when_fails("wipefs", 1, "device busy");
    let e = r.be.erase_everything(&mut no_report()).unwrap_err();
    assert!(e.message().contains("device busy"));
    assert!(!r.ran("mkfs"), "no new filesystem on a disk that did not wipe");
}

#[test]
fn erase_with_no_files_disk_is_an_error() {
    let mut r = Rig::new("");
    assert!(r.be.erase_everything(&mut no_report()).is_err());
    assert!(!r.ran("wipefs"));
}

// ------------------------------------------------------------------ reset

#[test]
fn reset_mounts_read_write_clears_state_and_unmounts() {
    let mut r = Rig::new("");
    r.partition(DATA_LABEL);
    r.touch("run/data/lib/pyxis/etc/upper/shadow", "x");
    r.touch("run/data/lib/pyxis/apps/a/appinfo.json", "x");
    r.touch("run/data/lib/pyxis/data/app/keep.txt", "x");
    r.touch("run/data/home/alex/keep.txt", "x");
    let sum = r.be.reset_keep_files(&mut no_report()).unwrap();
    assert!(sum.lines[0].contains("1 account"), "{:?}", sum.lines);
    assert!(!r.p("run/data/lib/pyxis/apps").exists());
    assert!(r.p("run/data/lib/pyxis/data/app/keep.txt").exists());
    assert!(r.p("run/data/home/alex/keep.txt").exists());
    let mount = r.log().into_iter().find(|l| l.starts_with("mount")).unwrap();
    assert!(mount.contains("-o rw"), "{mount}");
    assert!(r.pos("sync").unwrap() < r.pos("umount").unwrap());
}

#[test]
fn reset_on_a_locked_disk_refuses_instead_of_guessing() {
    let mut r = Rig::new("");
    r.partition(DATA_LABEL);
    r.script.lock().unwrap().rules_clear();
    r.when_stdout("cryptsetup isLuks", "");
    assert!(matches!(r.be.reset_keep_files(&mut no_report()), Err(Error::Refused(_))));
    assert!(!r.ran("mount"));
}

// ------------------------------------------------------------------- fsck

#[test]
fn fsck_reads_e2fscks_exit_code_as_the_bit_set_it_is() {
    for (code, want) in [
        (0, Some(FsckOutcome::Clean)),
        (1, Some(FsckOutcome::Repaired)),
        (2, Some(FsckOutcome::Repaired)),
        (4, Some(FsckOutcome::Damaged)),
        (5, Some(FsckOutcome::Damaged)),
        (8, None),
        (12, None),
        (-1, None),
    ] {
        let mut r = Rig::new("");
        r.partition(DATA_LABEL);
        r.script.lock().unwrap().when(
            "e2fsck",
            Output { status: code, stdout: "pyxis-data: 11/4096 files\n".into(), stderr: String::new() },
        );
        let got = r.be.fsck_data(&mut no_report());
        match want {
            Some(o) => assert_eq!(got.unwrap().outcome, o, "exit {code}"),
            None => assert!(got.is_err(), "exit {code}"),
        }
    }
}

#[test]
fn fsck_unmounts_first_and_says_when_a_restart_is_needed() {
    let mut r = Rig::new("");
    r.partition(DATA_LABEL);
    r.touch("run/data/x", "");
    r.be.mount_data(false).unwrap();
    r.script.lock().unwrap().when(
        "e2fsck",
        Output { status: 2, stdout: "pyxis-data: 11/4096 files\n".into(), stderr: String::new() },
    );
    let rep = r.be.fsck_data(&mut no_report()).unwrap();
    assert!(r.pos("umount").unwrap() < r.pos("e2fsck -f -y").unwrap());
    assert!(rep.detail.contains("Restart"), "{}", rep.detail);
}

// -------------------------------------------------------------------- USB

#[test]
fn usb_devices_come_from_lsblk_json() {
    let mut r = Rig::new("");
    r.when_stdout(
        "lsblk --json",
        r#"{"blockdevices":[{"path":"/dev/sda","type":"disk","rm":true,"hotplug":true,"tran":"usb","model":"X","size":8000000000,
            "children":[{"path":"/dev/sda1","type":"part","fstype":"vfat","label":"STICK","size":7999000000}]}]}"#,
    );
    let d = r.be.usb_devices().unwrap();
    assert_eq!(d, [UsbDevice { path: "/dev/sda1".into(), name: "STICK".into(), size_bytes: 7_999_000_000, fs: "vfat".into() }]);
}

fn copy_rig() -> Rig {
    let r = Rig::new("");
    r.partition(DATA_LABEL);
    r.touch("run/data/home/alex/thesis.odt", "x");
    r.touch("run/data/lib/pyxis/data/org.pyxis.notes/n.txt", "x");
    r.when_stdout("du -sb", "1000000\t/x\n");
    r.when_stdout("df", "     Avail\n 4000000000\n");
    r
}

#[test]
fn copy_makes_a_dated_folder_with_cp_a_on_a_unix_filesystem() {
    let mut r = copy_rig();
    let sum = r.be.copy_files_to_usb(&usb("/dev/sdb1", "ext4"), &mut no_report()).unwrap();
    assert!(sum.lines[0].contains("Pyxis-backup-2026-12-05"), "{:?}", sum.lines);
    let cps: Vec<_> = r.log().into_iter().filter(|l| l.starts_with("cp ")).collect();
    assert_eq!(cps.len(), 2);
    assert!(cps[0].starts_with("cp -a -- ") && cps[0].ends_with("Pyxis-backup-2026-12-05/home"), "{}", cps[0]);
    assert!(cps[1].ends_with("Pyxis-backup-2026-12-05/app-data"), "{}", cps[1]);
    // The drive is flushed, then let go.
    assert!(r.pos("sync").unwrap() < r.log().iter().rposition(|l| l.starts_with("umount")).unwrap());
    assert!(r.p("run/usb/Pyxis-backup-2026-12-05").is_dir());
}

#[test]
fn copy_to_fat_drops_ownership_and_does_not_follow_links() {
    let mut r = copy_rig();
    r.be.copy_files_to_usb(&usb("/dev/sdb1", "vfat"), &mut no_report()).unwrap();
    let cp = r.log().into_iter().find(|l| l.starts_with("cp ")).unwrap();
    assert!(cp.starts_with("cp -r --no-dereference --no-preserve=all -- "), "{cp}");
}

#[test]
fn a_drive_that_cannot_hold_links_is_a_warning_not_a_failure() {
    let mut r = copy_rig();
    r.when_fails("cp ", 1, "cp: cannot create symbolic link 'a': Operation not permitted");
    let sum = r.be.copy_files_to_usb(&usb("/dev/sdb1", "vfat"), &mut no_report()).unwrap();
    assert!(sum.lines.iter().any(|l| l.contains("links")), "{:?}", sum.lines);
    // The same complaint on a Unix filesystem is a real failure.
    let mut r = copy_rig();
    r.when_fails("cp ", 1, "cp: cannot create symbolic link 'a': Operation not permitted");
    assert!(r.be.copy_files_to_usb(&usb("/dev/sdb1", "ext4"), &mut no_report()).is_err());
}

#[test]
fn copy_refuses_when_the_drive_is_too_small_and_still_lets_go_of_it() {
    let mut r = copy_rig();
    r.when_stdout("df", "     Avail\n 2000000\n"); // 2 MB free, 2 MB needed + slack
    let e = r.be.copy_files_to_usb(&usb("/dev/sdb1", "ext4"), &mut no_report()).unwrap_err();
    assert!(matches!(e, Error::Refused(_)), "{e:?}");
    assert!(e.message().contains("free") && e.message().contains("need"), "{e}");
    assert!(!r.ran("cp "));
    assert!(r.ran("umount"));
}

#[test]
fn a_second_backup_on_the_same_day_gets_its_own_folder() {
    let mut r = copy_rig();
    r.touch("run/usb/Pyxis-backup-2026-12-05/old.txt", "");
    let sum = r.be.copy_files_to_usb(&usb("/dev/sdb1", "ext4"), &mut no_report()).unwrap();
    assert!(sum.lines[0].contains("Pyxis-backup-2026-12-05-2"), "{:?}", sum.lines);
    assert!(r.p("run/usb/Pyxis-backup-2026-12-05/old.txt").exists());
}

#[test]
fn copy_with_nothing_to_copy_says_so() {
    let mut r = Rig::new("");
    r.partition(DATA_LABEL);
    r.touch("run/data/lib/pyxis/uids.json", "{}");
    assert!(matches!(
        r.be.copy_files_to_usb(&usb("/dev/sdb1", "ext4"), &mut no_report()),
        Err(Error::Refused(_))
    ));
}

#[test]
fn a_failed_copy_unmounts_the_drive_and_reports_the_reason() {
    let mut r = copy_rig();
    r.when_fails("cp ", 1, "cp: error writing: No space left on device");
    let e = r.be.copy_files_to_usb(&usb("/dev/sdb1", "ext4"), &mut no_report()).unwrap_err();
    assert!(e.message().contains("No space"), "{e}");
    assert!(r.ran("umount"));
}

// -------------------------------------------------------------- reinstall

/// A drive with 0.7.2 on it, a disk with a bad 0.7.1 in slot B and 0.7.0 in A.
fn reinstall_rig(cmdline: &str) -> Rig {
    let r = Rig::new(cmdline);
    r.partition(ESP_LABEL);
    r.partition("pyxis_0.7.0");
    r.partition("pyxis_0.7.1");
    r.touch("sys/pyxis_0.7.1/partition", "3\n");
    r.touch("sys/pyxis_0.7.0/partition", "2\n");
    r.touch("run/esp/EFI/Linux/pyxis_0.7.0.efi", "old");
    r.touch("run/esp/EFI/Linux/pyxis_0.7.1+0-3.efi", "bad");
    r.touch("run/usb/pyxis/pyxis_0.7.2.root.raw.xz", "rootimage");
    r.touch("run/usb/pyxis/pyxis_0.7.2.efi", "newuki");
    r.touch(
        "run/usb/pyxis/SHA256SUMS",
        "aaa  pyxis_0.7.2.root.raw.xz\nbbb  pyxis_0.7.2.efi\n",
    );
    r.touch("run/usb/pyxis/SHA256SUMS.gpg", "sig");
    r.touch("keys/pyxis.gpg", "key");
    r.when_stdout("lsblk -no PKNAME", "sda\n");
    r
}

#[test]
fn a_reinstall_verifies_then_writes_over_the_failed_slot_then_boots_it_once() {
    let mut r = reinstall_rig("");
    let sum = r.be.reinstall_from_usb(&usb("/dev/sdb1", "vfat"), &mut no_report()).unwrap();
    assert!(sum.lines[0].contains("0.7.2") && sum.lines.iter().any(|l| l.contains("files were not touched")));

    let gpgv = r.pos("gpgv").unwrap();
    let sums = r.pos("sha256sum --check").unwrap();
    let remount = r.pos("mount -o remount,rw").unwrap();
    let write = r.pos("bash -c").unwrap();
    let label = r.pos("sfdisk --part-label").unwrap();
    let oneshot = r.pos("bootctl").unwrap();
    assert!(gpgv < sums && sums < remount && remount < write && write < label && label < oneshot, "{:?}", r.log());

    // The failed slot (pyxis_0.7.1 on /dev/sda3), relabelled for the new version.
    let write_line = &r.log()[write];
    assert!(write_line.contains("pyxis_0.7.2.root.raw.xz") && write_line.ends_with("by-partlabel/pyxis_0.7.1"), "{write_line}");
    assert!(r.log()[label].ends_with("/sda 3 pyxis_0.7.2"), "{}", r.log()[label]);
    assert!(write_line.contains("set -o pipefail"));

    // The bad slot's UKI is gone, the new one is in, the healthy one is untouched.
    assert!(!r.p("run/esp/EFI/Linux/pyxis_0.7.1+0-3.efi").exists());
    assert_eq!(fs::read_to_string(r.p("run/esp/EFI/Linux/pyxis_0.7.2+3.efi")).unwrap(), "newuki");
    assert!(r.p("run/esp/EFI/Linux/pyxis_0.7.0.efi").exists());
    assert!(!r.p("run/esp/EFI/Linux/pyxis_0.7.2+3.efi.part").exists());
    // systemd-boot names the entry without its counter.
    assert!(r.log()[oneshot].ends_with("set-oneshot pyxis_0.7.2.efi"));
    // Both mounts are let go.
    assert!(r.log().iter().filter(|l| l.starts_with("umount")).count() >= 2);
}

#[test]
fn the_old_uki_goes_before_the_partition_is_touched() {
    // If the write dies half way, the slot must not be bootable. The UKI is
    // removed first; prove it by failing the write and looking at the ESP.
    let mut r = reinstall_rig("");
    r.when_fails("bash -c", 1, "dd: error writing: No space left on device");
    let e = r.be.reinstall_from_usb(&usb("/dev/sdb1", "vfat"), &mut no_report()).unwrap_err();
    assert!(e.message().contains("No space"), "{e}");
    assert!(!r.p("run/esp/EFI/Linux/pyxis_0.7.1+0-3.efi").exists());
    assert!(!r.p("run/esp/EFI/Linux/pyxis_0.7.2+3.efi").exists());
    assert!(!r.ran("sfdisk"), "no relabel after a failed write");
    assert!(!r.ran("bootctl"));
}

#[test]
fn a_bad_signature_refuses_before_anything_is_written() {
    let mut r = reinstall_rig("");
    r.when_fails("gpgv", 1, "BAD signature");
    let e = r.be.reinstall_from_usb(&usb("/dev/sdb1", "vfat"), &mut no_report()).unwrap_err();
    assert!(matches!(e, Error::Refused(_)) && e.message().contains("not signed"), "{e:?}");
    assert!(!r.ran("bash -c") && !r.ran("mount -o remount,rw") && !r.ran("sfdisk"));
    assert!(r.p("run/esp/EFI/Linux/pyxis_0.7.1+0-3.efi").exists(), "the ESP is untouched");
}

#[test]
fn a_checksum_mismatch_refuses_before_anything_is_written() {
    let mut r = reinstall_rig("");
    r.when_fails("sha256sum", 1, "FAILED");
    let e = r.be.reinstall_from_usb(&usb("/dev/sdb1", "vfat"), &mut no_report()).unwrap_err();
    assert!(e.message().contains("damaged"), "{e}");
    assert!(!r.ran("bash -c"));
}

#[test]
fn files_the_checksum_list_does_not_name_are_refused() {
    let mut r = reinstall_rig("");
    r.touch("run/usb/pyxis/SHA256SUMS", "aaa  pyxis_0.7.2.root.raw.xz\n");
    let e = r.be.reinstall_from_usb(&usb("/dev/sdb1", "vfat"), &mut no_report()).unwrap_err();
    assert!(e.message().contains("not listed"), "{e}");
    assert!(!r.ran("bash -c"));
}

#[test]
fn unsigned_media_is_refused_unless_this_is_a_test_image() {
    let mut r = reinstall_rig("");
    fs::remove_file(r.p("run/usb/pyxis/SHA256SUMS.gpg")).unwrap();
    let e = r.be.reinstall_from_usb(&usb("/dev/sdb1", "vfat"), &mut no_report()).unwrap_err();
    assert!(e.message().contains("not signed"), "{e}");
    assert!(!r.ran("bash -c"));

    let mut r = reinstall_rig(CMDLINE_UNSIGNED);
    fs::remove_file(r.p("run/usb/pyxis/SHA256SUMS.gpg")).unwrap();
    let sum = r.be.reinstall_from_usb(&usb("/dev/sdb1", "vfat"), &mut no_report()).unwrap();
    assert!(sum.lines.iter().any(|l| l.contains("not signed (test image)")), "{:?}", sum.lines);
    assert!(!r.ran("gpgv"));
}

#[test]
fn a_recovery_with_no_key_cannot_check_a_signature_and_says_so() {
    let mut r = reinstall_rig("");
    fs::remove_file(r.p("keys/pyxis.gpg")).unwrap();
    let e = r.be.reinstall_from_usb(&usb("/dev/sdb1", "vfat"), &mut no_report()).unwrap_err();
    assert!(e.message().contains("no key"), "{e}");
    assert!(!r.ran("bash -c"));
}

#[test]
fn a_drive_with_no_install_files_is_refused_by_both_steps() {
    let mut r = Rig::new("");
    let d = usb("/dev/sdb1", "vfat");
    assert!(matches!(r.be.find_install_image(&d), Err(Error::Refused(_))));
    assert!(matches!(r.be.reinstall_from_usb(&d, &mut no_report()), Err(Error::Refused(_))));
    assert!(r.ran("umount"), "the drive is let go on every path");
}

#[test]
fn find_install_image_names_the_version_and_size() {
    let mut r = reinstall_rig("");
    let img = r.be.find_install_image(&usb("/dev/sdb1", "vfat")).unwrap();
    assert_eq!(img, InstallImage { version: "0.7.2".into(), size_bytes: 9 });
}

// ------------------------------------------------------------------- logs

#[test]
fn the_recovery_log_is_this_sessions_journal() {
    let mut r = Rig::new("");
    r.when_stdout("journalctl", "line one\nline two\n");
    assert_eq!(r.be.boot_logs(LogSource::Recovery, 50).unwrap(), ["line one", "line two"]);
    let c = r.log().into_iter().find(|l| l.starts_with("journalctl")).unwrap();
    assert!(c.contains("-b 0") && c.contains("-n 50") && !c.contains("--directory"), "{c}");
}

#[test]
fn earlier_boots_are_read_from_the_journal_on_the_data_disk() {
    let mut r = Rig::new("");
    r.partition(DATA_LABEL);
    r.touch("run/data/log/journal/abc/system.journal", "");
    r.when_stdout("journalctl", "a\n");
    r.be.boot_logs(LogSource::LastBoot, 200).unwrap();
    r.be.boot_logs(LogSource::PreviousBoot, 200).unwrap();
    let cs: Vec<_> = r.log().into_iter().filter(|l| l.starts_with("journalctl")).collect();
    assert!(cs[0].contains("--directory") && cs[0].contains("log/journal") && cs[0].contains("-b 0"), "{}", cs[0]);
    assert!(cs[1].contains("-b -1"), "{}", cs[1]);
}

#[test]
fn no_saved_journal_is_a_plain_message() {
    let mut r = Rig::new("");
    r.partition(DATA_LABEL);
    r.touch("run/data/lib/pyxis/x", "");
    assert!(matches!(r.be.boot_logs(LogSource::LastBoot, 10), Err(Error::Refused(_))));
}

// ------------------------------------------------------------------- auth

const DEV: &str = "pyxis.recovery.dev=1";

/// A disk whose image knows `geckouser`'s password and whose overlay may
/// override it.
fn auth_rig(cmdline: &str, image_pw: &str) -> Rig {
    let r = Rig::new(cmdline);
    r.partition(ESP_LABEL);
    r.partition(DATA_LABEL);
    r.partition("pyxis_0.7.0");
    r.touch("run/esp/EFI/Linux/pyxis_0.7.0.efi", "");
    r.touch("run/data/lib/pyxis/x", "");
    let hash = if image_pw.is_empty() { "*".into() } else { hash_for_tests(image_pw) };
    r.touch("run/root/etc/shadow", &format!("root:*:1:::::\ngeckouser:{hash}:1:::::\n"));
    r
}

#[test]
fn dev_images_open_the_shell_with_no_password() {
    let mut r = auth_rig(DEV, "pyxis");
    assert_eq!(r.be.auth_mode().unwrap(), AuthMode::Dev);
    assert_eq!(r.be.check_password("anything").unwrap(), PasswordCheck::Granted);
    assert_eq!(r.be.root_shell().unwrap(), ShellEnd::Returned);
    assert_eq!(r.shell_runs.load(Ordering::SeqCst), 1);
}

#[test]
fn the_images_password_is_checked_when_the_overlay_has_none() {
    let mut r = auth_rig("", "pyxis");
    assert_eq!(r.be.auth_mode().unwrap(), AuthMode::Password { user: "geckouser".into() });
    assert_eq!(r.be.check_password("wrong").unwrap(), PasswordCheck::Wrong { attempts_left: 4 });
    assert_eq!(r.be.check_password("pyxis").unwrap(), PasswordCheck::Granted);
}

#[test]
fn a_password_changed_since_install_lives_in_the_overlay_and_wins() {
    let mut r = auth_rig("", "installpw");
    r.touch(
        "run/data/lib/pyxis/etc/upper/shadow",
        &format!("geckouser:{}:1:::::\n", hash_for_tests("newpw")),
    );
    assert_eq!(r.be.check_password("installpw").unwrap(), PasswordCheck::Wrong { attempts_left: 4 });
    assert_eq!(r.be.check_password("newpw").unwrap(), PasswordCheck::Granted);
}

#[test]
fn the_session_user_is_the_one_the_installer_wrote() {
    let mut r = auth_rig("", "x");
    r.touch("run/data/lib/pyxis/session-user", "alex\n");
    r.touch(
        "run/data/lib/pyxis/etc/upper/shadow",
        &format!("alex:{}:1:::::\n", hash_for_tests("alexpw")),
    );
    assert_eq!(r.be.auth_mode().unwrap(), AuthMode::Password { user: "alex".into() });
    assert_eq!(r.be.check_password("alexpw").unwrap(), PasswordCheck::Granted);
    // A garbage name in that file is not trusted: back to the default user
    // (who has no line in this overlay's shadow, so no password here).
    r.touch("run/data/lib/pyxis/session-user", "../../etc\n");
    assert_eq!(r.be.auth_mode().unwrap(), AuthMode::NoPassword { user: "geckouser".into() });
}

#[test]
fn an_account_with_no_password_is_not_checkable_and_never_granted() {
    let mut r = auth_rig("", "");
    assert_eq!(r.be.auth_mode().unwrap(), AuthMode::NoPassword { user: "geckouser".into() });
    assert!(matches!(r.be.check_password(""), Err(Error::Refused(_))));
    assert!(matches!(r.be.check_password("*"), Err(Error::Refused(_))));
}

#[test]
fn locked_files_hide_the_account_list_so_the_gate_waits_for_the_unlock() {
    let mut r = auth_rig("", "pyxis");
    r.script.lock().unwrap().rules_clear();
    r.when_stdout("cryptsetup isLuks", "");
    assert_eq!(r.be.auth_mode().unwrap(), AuthMode::Locked);
    // Dev images need no list.
    let mut r = auth_rig(DEV, "pyxis");
    r.script.lock().unwrap().rules_clear();
    r.when_stdout("cryptsetup isLuks", "");
    assert_eq!(r.be.auth_mode().unwrap(), AuthMode::Dev);
}

#[test]
fn too_many_wrong_passwords_lock_out_the_right_one_and_survive_a_restart() {
    let mut r = auth_rig("", "pyxis");
    for _ in 0..4 {
        assert!(matches!(r.be.check_password("no").unwrap(), PasswordCheck::Wrong { .. }));
    }
    assert_eq!(r.be.check_password("no").unwrap(), PasswordCheck::Wait { seconds: 30 });
    assert_eq!(r.be.check_password("pyxis").unwrap(), PasswordCheck::Wait { seconds: 30 });
    // 10 s later it is still waiting; the saved state is what says so.
    r.now.fetch_add(10_000, Ordering::SeqCst);
    assert_eq!(r.be.check_password("pyxis").unwrap(), PasswordCheck::Wait { seconds: 20 });
    r.now.fetch_add(20_000, Ordering::SeqCst);
    assert_eq!(r.be.check_password("pyxis").unwrap(), PasswordCheck::Granted);
}

// -------------------------------------------------------------- lifecycle

#[test]
fn reboot_and_power_off_flush_and_unmount_first() {
    for (call, cmd) in [(0, "systemctl reboot"), (1, "systemctl poweroff")] {
        let mut r = Rig::new("");
        r.partition(ESP_LABEL);
        r.be.mount_esp(false).unwrap();
        if call == 0 {
            r.be.reboot().unwrap();
        } else {
            r.be.power_off().unwrap();
        }
        let sync = r.pos("sync").unwrap();
        let umount = r.pos("umount").unwrap();
        assert!(sync < umount && umount < r.pos(cmd).unwrap(), "{:?}", r.log());
    }
}

#[test]
fn the_shell_gets_the_files_mounted_when_they_are_readable() {
    let mut r = Rig::new("");
    r.partition(DATA_LABEL);
    r.be.root_shell().unwrap();
    assert!(r.ran("mount -o rw"));
    // A locked volume is left alone: the shell can run cryptsetup itself.
    let mut r = Rig::new("");
    r.partition(DATA_LABEL);
    r.script.lock().unwrap().rules_clear();
    r.when_stdout("cryptsetup isLuks", "");
    r.be.root_shell().unwrap();
    assert!(!r.ran("mount"));
}
