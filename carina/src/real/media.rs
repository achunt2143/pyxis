//! Finding things on USB drives: which partitions are USB sticks, and the
//! Pyxis install files on one.
//!
//! An install drive carries a channel directory as the update server serves
//! it (plan §4.1): `SHA256SUMS`, `SHA256SUMS.gpg`, `pyxis_<ver>.root.raw.zst`
//! and `pyxis_<ver>.efi`, at the root of the drive or under `pyxis/`.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde_json::Value;

use super::uki::version_cmp;
use crate::backend::UsbDevice;

/// Filesystems the recovery image can mount.
const MOUNTABLE: [&str; 8] = ["vfat", "exfat", "ext2", "ext3", "ext4", "ntfs", "btrfs", "xfs"];

/// Filesystems that keep Unix ownership and modes, so `cp -a` is faithful.
pub fn keeps_ownership(fs: &str) -> bool {
    matches!(fs, "ext2" | "ext3" | "ext4" | "btrfs" | "xfs" | "f2fs")
}

fn flag(v: &Value) -> bool {
    // util-linux older than 2.33 prints "0"/"1", newer prints booleans.
    match v {
        Value::Bool(b) => *b,
        Value::String(s) => s == "1" || s == "true",
        Value::Number(n) => n.as_u64() == Some(1),
        _ => false,
    }
}

fn number(v: &Value) -> u64 {
    match v {
        Value::Number(n) => n.as_u64().unwrap_or(0),
        Value::String(s) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// The USB partitions in `lsblk --json --bytes -o PATH,TYPE,RM,HOTPLUG,TRAN,
/// FSTYPE,LABEL,MODEL,SIZE` output. A removable or USB-attached partition (or
/// a bare stick with a filesystem and no partition table) with a filesystem
/// we can mount. The disk's own TRAN/RM apply to its partitions.
pub fn parse_usb_devices(lsblk_json: &str) -> Vec<UsbDevice> {
    let Ok(v) = serde_json::from_str::<Value>(lsblk_json) else { return vec![] };
    let mut out = Vec::new();
    for disk in v["blockdevices"].as_array().into_iter().flatten() {
        let removable = flag(&disk["rm"]) || flag(&disk["hotplug"]) || text(&disk["tran"]) == "usb";
        if !removable {
            continue;
        }
        let model = text(&disk["model"]).trim().to_string();
        let mut candidates: Vec<&Value> = disk["children"].as_array().into_iter().flatten().collect();
        if candidates.is_empty() {
            candidates.push(disk); // a stick formatted without a partition table
        }
        for c in candidates {
            let fs = text(&c["fstype"]);
            if !MOUNTABLE.contains(&fs) || !matches!(text(&c["type"]), "part" | "disk") {
                continue;
            }
            let label = text(&c["label"]).trim();
            let name = if !label.is_empty() {
                label.to_string()
            } else if !model.is_empty() {
                model.clone()
            } else {
                "USB drive".to_string()
            };
            out.push(UsbDevice {
                path: text(&c["path"]).to_string(),
                name,
                size_bytes: number(&c["size"]),
                fs: fs.to_string(),
            });
        }
    }
    out.retain(|d| !d.path.is_empty());
    out
}

/// Install files found on a drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub version: String,
    pub dir: PathBuf,
    pub root_image: PathBuf,
    pub uki: PathBuf,
    pub sums: PathBuf,
    pub sums_sig: Option<PathBuf>,
    pub root_size: u64,
}

/// The newest version under `mount` that has both its root image and UKI.
pub fn find_install_files(mount: &Path) -> Option<Found> {
    let mut best: Option<Found> = None;
    for dir in [mount.to_path_buf(), mount.join("pyxis"), mount.join("Pyxis")] {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(version) = name
                .strip_prefix("pyxis_")
                .and_then(|n| n.strip_suffix(".root.raw.zst"))
            else {
                continue;
            };
            let uki = dir.join(format!("pyxis_{version}.efi"));
            let sums = dir.join("SHA256SUMS");
            if !uki.is_file() || !sums.is_file() || version.is_empty() {
                continue;
            }
            let sig = dir.join("SHA256SUMS.gpg");
            let cand = Found {
                version: version.to_string(),
                root_size: entry.metadata().map(|m| m.len()).unwrap_or(0),
                root_image: entry.path(),
                uki,
                sums,
                sums_sig: sig.is_file().then_some(sig),
                dir: dir.clone(),
            };
            if best.as_ref().map_or(true, |b| version_cmp(&cand.version, &b.version).is_gt()) {
                best = Some(cand);
            }
        }
    }
    best
}

/// The lines of `sums` (sha256sum format) naming exactly `files`, or `None` if
/// one of them is not listed. Checking only what we install, with the
/// signature covering the whole list.
pub fn sums_for(sums: &str, files: &[&str]) -> Option<String> {
    let mut out = String::new();
    for want in files {
        let line = sums.lines().find(|l| {
            let name = l.split_once(char::is_whitespace).map(|x| x.1.trim_start().trim_start_matches('*'));
            name == Some(*want)
        })?;
        out.push_str(line.trim_end());
        out.push('\n');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LSBLK: &str = r#"{
      "blockdevices": [
        {"path":"/dev/nvme0n1","type":"disk","rm":false,"hotplug":false,"tran":"nvme","fstype":null,"label":null,"model":"Samsung SSD","size":512000000000,
         "children":[
           {"path":"/dev/nvme0n1p1","type":"part","fstype":"vfat","label":"PYXIS-ESP","size":1073741824},
           {"path":"/dev/nvme0n1p4","type":"part","fstype":"ext4","label":"pyxis-data","size":400000000000}]},
        {"path":"/dev/sda","type":"disk","rm":"1","hotplug":"1","tran":"usb","fstype":null,"label":null,"model":"Ultra USB 3.0  ","size":"32000000000",
         "children":[
           {"path":"/dev/sda1","type":"part","fstype":"exfat","label":"BACKUP","size":"31999000000"},
           {"path":"/dev/sda2","type":"part","fstype":"crypto_LUKS","label":null,"size":1000000}]},
        {"path":"/dev/sdb","type":"disk","rm":true,"hotplug":true,"tran":"usb","fstype":"vfat","label":null,"model":"Cruzer","size":8000000000}
      ]}"#;

    #[test]
    fn only_usb_partitions_with_a_mountable_filesystem_are_offered() {
        let d = parse_usb_devices(LSBLK);
        assert_eq!(d.len(), 2, "{d:?}");
        assert_eq!(d[0].path, "/dev/sda1");
        assert_eq!(d[0].name, "BACKUP");
        assert_eq!(d[0].size_bytes, 31_999_000_000);
        // A stick with no partition table is the disk itself, named by model.
        assert_eq!(d[1].path, "/dev/sdb");
        assert_eq!(d[1].name, "Cruzer");
    }

    #[test]
    fn the_internal_disk_is_never_offered() {
        let d = parse_usb_devices(LSBLK);
        assert!(d.iter().all(|x| !x.path.contains("nvme")));
        assert!(parse_usb_devices("not json").is_empty());
    }

    #[test]
    fn ownership_is_kept_only_where_the_filesystem_can() {
        assert!(keeps_ownership("ext4") && keeps_ownership("btrfs"));
        assert!(!keeps_ownership("vfat") && !keeps_ownership("exfat") && !keeps_ownership("ntfs"));
    }

    fn put(p: &Path, n: usize) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![0u8; n]).unwrap();
    }

    #[test]
    fn the_newest_complete_version_is_found_under_the_drives_root_or_pyxis() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        put(&r.join("pyxis/pyxis_0.7.0.root.raw.zst"), 10);
        put(&r.join("pyxis/pyxis_0.7.0.efi"), 1);
        put(&r.join("pyxis/pyxis_0.7.1.root.raw.zst"), 20);
        put(&r.join("pyxis/pyxis_0.7.1.efi"), 1);
        put(&r.join("pyxis/pyxis_0.7.2.root.raw.zst"), 30); // no UKI: incomplete
        put(&r.join("pyxis/SHA256SUMS"), 1);
        put(&r.join("pyxis/SHA256SUMS.gpg"), 1);
        let f = find_install_files(r).unwrap();
        assert_eq!(f.version, "0.7.1");
        assert_eq!(f.root_size, 20);
        assert!(f.sums_sig.is_some());
        assert_eq!(f.dir, r.join("pyxis"));
    }

    #[test]
    fn files_without_a_sums_list_are_not_an_install_drive() {
        let d = tempfile::tempdir().unwrap();
        put(&d.path().join("pyxis_0.7.1.root.raw.zst"), 1);
        put(&d.path().join("pyxis_0.7.1.efi"), 1);
        assert_eq!(find_install_files(d.path()), None);
        assert_eq!(find_install_files(&d.path().join("absent")), None);
    }

    #[test]
    fn unsigned_media_is_found_but_says_so() {
        let d = tempfile::tempdir().unwrap();
        put(&d.path().join("pyxis_0.7.1.root.raw.zst"), 1);
        put(&d.path().join("pyxis_0.7.1.efi"), 1);
        put(&d.path().join("SHA256SUMS"), 1);
        assert_eq!(find_install_files(d.path()).unwrap().sums_sig, None);
    }

    #[test]
    fn the_sums_we_check_name_exactly_the_files_we_install() {
        let sums = "aaa  pyxis_0.7.1.root.raw.zst\nbbb *pyxis_0.7.1.efi\nccc  pyxis_0.7.1.json\n";
        let got = sums_for(sums, &["pyxis_0.7.1.root.raw.zst", "pyxis_0.7.1.efi"]).unwrap();
        assert_eq!(got, "aaa  pyxis_0.7.1.root.raw.zst\nbbb *pyxis_0.7.1.efi\n");
        // A file the list doesn't name can't be verified: refuse.
        assert_eq!(sums_for(sums, &["pyxis_0.7.1.root.raw.zst", "pyxis_0.7.9.efi"]), None);
        // A longer name that merely ends the same is not a match.
        assert_eq!(sums_for("aaa  evil_pyxis_0.7.1.efi\n", &["pyxis_0.7.1.efi"]), None);
    }
}
