//! Edits to the mounted data partition, as plain file operations so they are
//! testable on a temp directory.
//!
//! The data partition is mounted at `/var` on a running Pyxis, so in
//! recovery its root holds `lib/pyxis/…` and `home/…` (plan §1, §2).

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::backend::{Error, Result};

/// Under `lib/pyxis`, kept by a reset: apps' own data, and the uid table
/// (the uids data directories belong to are never reused, so losing the table
/// would orphan them).
pub const RESET_KEEPS: [&str; 2] = ["data", "uids.json"];

/// The writable `/etc` overlay's two directories. Emptied, not removed: the
/// initrd mounts overlayfs over them at the next boot.
pub const ETC_DIRS: [&str; 2] = ["etc/upper", "etc/work"];

fn is_real_dir(p: &Path) -> bool {
    fs::symlink_metadata(p).map(|m| m.is_dir()).unwrap_or(false)
}

/// Removes everything inside `dir`, never following a link. Returns how many
/// entries it removed.
fn clear_dir(dir: &Path) -> io::Result<usize> {
    let mut n = 0;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        // `remove_dir_all` removes a symlink to a directory as a link.
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(&path)?;
        } else {
            fs::remove_file(&path)?;
        }
        n += 1;
    }
    Ok(n)
}

/// What a reset removed, for the screen after.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ResetCounts {
    pub etc_files: usize,
    pub state_entries: usize,
}

/// Resets Pyxis's own state on the data partition mounted at `data`: clears
/// the `/etc` overlay and everything in `lib/pyxis` except [`RESET_KEEPS`].
/// Homes (`home/`) and apps' data are not touched.
///
/// `lib` and `lib/pyxis` must be real directories: the disk is writable by
/// the user, so a planted link there must not send this elsewhere.
pub fn reset_state(data: &Path, mut progress: impl FnMut(&str, f32)) -> Result<ResetCounts> {
    let lib = data.join("lib");
    let pyxis = lib.join("pyxis");
    if !is_real_dir(&lib) || !is_real_dir(&pyxis) {
        return Err(Error::refused(
            "This disk has no Pyxis settings to reset. Is it the right disk?",
        ));
    }
    let fail = |what: &str, e: io::Error| Error::failed(format!("Could not clear {what}: {e}"));
    let mut counts = ResetCounts::default();

    progress("Clearing accounts and settings", 0.2);
    for d in ETC_DIRS {
        let dir = pyxis.join(d);
        if is_real_dir(&dir) {
            counts.etc_files += clear_dir(&dir).map_err(|e| fail(d, e))?;
        }
    }

    progress("Clearing installed apps and Pyxis's state", 0.6);
    let etc_root = pyxis.join("etc");
    let entries: Vec<PathBuf> = fs::read_dir(&pyxis)
        .map_err(|e| fail("lib/pyxis", e))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    for path in entries {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if RESET_KEEPS.contains(&name) || path == etc_root {
            continue;
        }
        let r = if fs::symlink_metadata(&path).map(|m| m.is_dir()).unwrap_or(false) {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
        r.map_err(|e| fail(name, e))?;
        counts.state_entries += 1;
    }
    progress("Done", 1.0);
    Ok(counts)
}

/// `(year, month, day)` for days since 1970-01-01 (Howard Hinnant's
/// civil-from-days).
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `Pyxis-backup-2026-12-05`, and `-2`, `-3`… if `taken(name)`.
pub fn backup_dir_name(epoch_secs: u64, taken: impl Fn(&str) -> bool) -> String {
    let (y, m, d) = civil_from_days((epoch_secs / 86_400) as i64);
    let base = format!("Pyxis-backup-{y:04}-{m:02}-{d:02}");
    if !taken(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|c| !taken(c))
        .expect("an endless range")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn touch(p: &Path) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b"x").unwrap();
    }

    fn data_tree() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        touch(&r.join("lib/pyxis/etc/upper/shadow"));
        touch(&r.join("lib/pyxis/etc/upper/passwd"));
        touch(&r.join("lib/pyxis/etc/work/work/x"));
        touch(&r.join("lib/pyxis/apps/weather/appinfo.json"));
        touch(&r.join("lib/pyxis/profiles/bloom/prefs.js"));
        touch(&r.join("lib/pyxis/session-user"));
        touch(&r.join("lib/pyxis/migrations.json"));
        touch(&r.join("lib/pyxis/uids.json"));
        touch(&r.join("lib/pyxis/data/org.pyxis.notes/note1.txt"));
        touch(&r.join("home/alex/Documents/thesis.odt"));
        touch(&r.join("log/journal/abc/system.journal"));
        d
    }

    #[test]
    fn reset_clears_the_settings_and_keeps_files_and_app_data() {
        let d = data_tree();
        let r = d.path();
        let counts = reset_state(r, |_, _| {}).unwrap();

        // Gone.
        for gone in [
            "lib/pyxis/etc/upper/shadow",
            "lib/pyxis/etc/upper/passwd",
            "lib/pyxis/etc/work/work",
            "lib/pyxis/apps",
            "lib/pyxis/profiles",
            "lib/pyxis/session-user",
            "lib/pyxis/migrations.json",
        ] {
            assert!(!r.join(gone).exists(), "{gone} should be gone");
        }
        // Kept: the overlay's directories themselves, app data, the uid table,
        // homes and the journal.
        for kept in [
            "lib/pyxis/etc/upper",
            "lib/pyxis/etc/work",
            "lib/pyxis/uids.json",
            "lib/pyxis/data/org.pyxis.notes/note1.txt",
            "home/alex/Documents/thesis.odt",
            "log/journal/abc/system.journal",
        ] {
            assert!(r.join(kept).exists(), "{kept} should be kept");
        }
        assert_eq!(counts.etc_files, 3);
        assert_eq!(counts.state_entries, 4); // apps, profiles, session-user, migrations.json
    }

    #[test]
    fn reset_is_safe_to_run_twice() {
        let d = data_tree();
        reset_state(d.path(), |_, _| {}).unwrap();
        let again = reset_state(d.path(), |_, _| {}).unwrap();
        assert_eq!(again, ResetCounts::default());
    }

    #[test]
    fn reset_refuses_a_disk_that_is_not_pyxis() {
        let d = tempfile::tempdir().unwrap();
        touch(&d.path().join("Documents/a.txt"));
        let e = reset_state(d.path(), |_, _| {}).unwrap_err();
        assert!(matches!(e, Error::Refused(_)));
        assert!(d.path().join("Documents/a.txt").exists());
    }

    #[test]
    fn reset_does_not_follow_a_planted_link_out_of_the_disk() {
        let outside = tempfile::tempdir().unwrap();
        touch(&outside.path().join("precious.txt"));
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("lib")).unwrap();
        symlink(outside.path(), d.path().join("lib/pyxis")).unwrap();
        assert!(reset_state(d.path(), |_, _| {}).is_err());
        assert!(outside.path().join("precious.txt").exists());

        // And a link inside the state is removed as a link, not followed.
        let d = data_tree();
        symlink(outside.path(), d.path().join("lib/pyxis/apps/escape")).unwrap();
        symlink(outside.path(), d.path().join("lib/pyxis/etc/upper/escape")).unwrap();
        reset_state(d.path(), |_, _| {}).unwrap();
        assert!(outside.path().join("precious.txt").exists());
    }

    #[test]
    fn dates_come_out_right() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_000), (2022, 1, 8));
        // 2026-12-05 00:00:00 UTC
        assert_eq!(civil_from_days(20_792), (2026, 12, 5));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
    }

    #[test]
    fn a_backup_folder_never_overwrites_an_earlier_one() {
        let t = 20_792 * 86_400 + 3_600;
        assert_eq!(backup_dir_name(t, |_| false), "Pyxis-backup-2026-12-05");
        assert_eq!(
            backup_dir_name(t, |n| n == "Pyxis-backup-2026-12-05"),
            "Pyxis-backup-2026-12-05-2"
        );
        assert_eq!(
            backup_dir_name(t, |n| n.starts_with("Pyxis-backup-2026-12-05") && !n.ends_with("-3")),
            "Pyxis-backup-2026-12-05-3"
        );
    }
}
