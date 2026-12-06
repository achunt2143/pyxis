//! The ESP's UKIs: which versions are installed, which one systemd-boot would
//! start, and which slot a reinstall should overwrite.
//!
//! File names are `pyxis_<ver>[+<left>[-<done>]].efi` (plan §1, §4.2). The
//! recovery UKI is `pyxis-recovery.efi`: a hyphen, so it never matches.

use std::cmp::Ordering;

use crate::backend::Slot;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UkiName {
    pub version: String,
    pub tries_left: Option<u32>,
    pub tries_done: Option<u32>,
}

pub fn parse_uki_name(file: &str) -> Option<UkiName> {
    let stem = file.strip_suffix(".efi")?.strip_prefix("pyxis_")?;
    if stem.is_empty() {
        return None;
    }
    let (version, counters) = match stem.rsplit_once('+') {
        Some((v, c)) => (v, Some(c)),
        None => (stem, None),
    };
    if version.is_empty() {
        return None;
    }
    let (tries_left, tries_done) = match counters {
        None => (None, None),
        Some(c) => {
            let (l, d) = match c.split_once('-') {
                Some((l, d)) => (l, Some(d)),
                None => (c, None),
            };
            (Some(l.parse().ok()?), match d {
                Some(d) => Some(d.parse().ok()?),
                None => None,
            })
        }
    };
    Some(UkiName { version: version.to_string(), tries_left, tries_done })
}

/// Natural version order: runs of digits compare as numbers, the rest as
/// text. An approximation of systemd's `strverscmp_improved`, which is what
/// systemd-boot sorts entries with; close enough to say which entry is first.
pub fn version_cmp(a: &str, b: &str) -> Ordering {
    fn chunks(s: &str) -> Vec<(bool, &str)> {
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
    let (ca, cb) = (chunks(a), chunks(b));
    for (x, y) in ca.iter().zip(&cb) {
        let ord = match (x.0, y.0) {
            (true, true) => {
                let (nx, ny) = (x.1.trim_start_matches('0'), y.1.trim_start_matches('0'));
                nx.len().cmp(&ny.len()).then_with(|| nx.cmp(ny))
            }
            _ => x.1.cmp(y.1),
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    // A release is newer than its own pre-release: "0.7.0" > "0.7.0-alpha7".
    ca.len().cmp(&cb.len()).reverse()
}

/// Turns the ESP's file names into slots, newest first, with the one
/// systemd-boot would start marked: the newest that still has tries left.
pub fn slots_from_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<Slot> {
    let mut slots: Vec<Slot> = names
        .into_iter()
        .filter_map(|n| {
            let u = parse_uki_name(n)?;
            Some(Slot {
                entry_id: format!("pyxis_{}.efi", u.version),
                version: u.version,
                file: n.to_string(),
                tries_left: u.tries_left,
                bad: u.tries_left == Some(0),
                is_default: false,
            })
        })
        .collect();
    slots.sort_by(|a, b| version_cmp(&b.version, &a.version));
    if let Some(first) = slots.iter_mut().find(|s| !s.bad) {
        first.is_default = true;
    }
    slots
}

/// A root partition on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootPart {
    pub path: String,
    /// `pyxis_<ver>` or `_empty`.
    pub label: String,
}

impl RootPart {
    pub fn version(&self) -> Option<&str> {
        self.label.strip_prefix("pyxis_")
    }
}

/// Which root partition a reinstall should overwrite. First a slot whose
/// version did not start properly, then an empty one, then the oldest; never
/// the newest healthy slot if there is another choice.
pub fn choose_target<'a>(parts: &'a [RootPart], slots: &[Slot]) -> Option<&'a RootPart> {
    let slot_of = |p: &RootPart| p.version().and_then(|v| slots.iter().find(|s| s.version == v));
    // 0: can't start (its UKI failed or is missing), 1: empty, 2: healthy.
    let rank = |p: &RootPart| -> u8 {
        match slot_of(p) {
            Some(s) if s.bad => 0,
            None if p.label == "_empty" => 1,
            None => 0,
            Some(_) => 2,
        }
    };
    let mut best: Option<&RootPart> = None;
    for p in parts {
        let better = match best {
            None => true,
            Some(b) => {
                let (rp, rb) = (rank(p), rank(b));
                rp < rb
                    || (rp == rb
                        && rp == 2
                        && version_cmp(p.version().unwrap_or(""), b.version().unwrap_or("")) == Ordering::Less)
            }
        };
        if better {
            best = Some(p);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_parse_with_and_without_counters() {
        let u = parse_uki_name("pyxis_0.7.1+2-1.efi").unwrap();
        assert_eq!((u.version.as_str(), u.tries_left, u.tries_done), ("0.7.1", Some(2), Some(1)));
        let u = parse_uki_name("pyxis_0.7.1+0.efi").unwrap();
        assert_eq!((u.tries_left, u.tries_done), (Some(0), None));
        let u = parse_uki_name("pyxis_0.7.0-alpha7.efi").unwrap();
        assert_eq!((u.version.as_str(), u.tries_left), ("0.7.0-alpha7", None));
    }

    #[test]
    fn other_files_are_not_slots() {
        for n in ["pyxis-recovery.efi", "pyxis_.efi", "pyxis_0.7.1.conf", "linux.efi", "pyxis_0.7+x-y.efi", "pyxis_+1.efi"] {
            assert_eq!(parse_uki_name(n), None, "{n}");
        }
    }

    #[test]
    fn versions_sort_naturally_and_a_release_beats_its_prerelease() {
        assert_eq!(version_cmp("0.7.10", "0.7.9"), Ordering::Greater);
        assert_eq!(version_cmp("0.7.0", "0.7.0-alpha7"), Ordering::Greater);
        assert_eq!(version_cmp("0.6.0-alpha6", "0.7.0-alpha7"), Ordering::Less);
        assert_eq!(version_cmp("0.7.0-alpha10", "0.7.0-alpha9"), Ordering::Greater);
        assert_eq!(version_cmp("1.0", "1.0"), Ordering::Equal);
        assert_eq!(version_cmp("007", "7"), Ordering::Equal);
    }

    #[test]
    fn the_default_is_the_newest_slot_that_still_has_tries() {
        let slots = slots_from_names(["pyxis_0.7.0.efi", "pyxis_0.7.1+0-3.efi", "pyxis-recovery.efi"]);
        // The id systemd-boot gives the entry has no counter; the file keeps it.
        let bad = slots.iter().find(|s| s.version == "0.7.1").unwrap();
        assert_eq!((bad.entry_id.as_str(), bad.file.as_str()), ("pyxis_0.7.1.efi", "pyxis_0.7.1+0-3.efi"));
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0].version, "0.7.1");
        assert!(slots[0].bad && !slots[0].is_default);
        assert!(slots[1].is_default && !slots[1].bad);
    }

    #[test]
    fn a_new_slot_on_trial_is_the_default() {
        let slots = slots_from_names(["pyxis_0.7.0.efi", "pyxis_0.7.1+3.efi"]);
        assert!(slots[0].is_default);
        assert_eq!(slots[0].tries_left, Some(3));
    }

    #[test]
    fn with_every_slot_bad_there_is_no_default() {
        let slots = slots_from_names(["pyxis_0.7.0+0-3.efi", "pyxis_0.7.1+0-3.efi"]);
        assert!(slots.iter().all(|s| s.bad && !s.is_default));
    }

    fn part(path: &str, label: &str) -> RootPart {
        RootPart { path: path.into(), label: label.into() }
    }

    #[test]
    fn a_reinstall_replaces_the_slot_that_failed() {
        let parts = [part("/dev/sda2", "pyxis_0.7.0"), part("/dev/sda3", "pyxis_0.7.1")];
        let slots = slots_from_names(["pyxis_0.7.0.efi", "pyxis_0.7.1+0-3.efi"]);
        assert_eq!(choose_target(&parts, &slots).unwrap().path, "/dev/sda3");
    }

    #[test]
    fn an_empty_slot_is_taken_before_a_healthy_one() {
        let parts = [part("/dev/sda2", "pyxis_0.7.0"), part("/dev/sda3", "_empty")];
        let slots = slots_from_names(["pyxis_0.7.0.efi"]);
        assert_eq!(choose_target(&parts, &slots).unwrap().path, "/dev/sda3");
    }

    #[test]
    fn with_two_healthy_slots_the_older_goes() {
        let parts = [part("/dev/sda2", "pyxis_0.7.1"), part("/dev/sda3", "pyxis_0.7.0")];
        let slots = slots_from_names(["pyxis_0.7.1.efi", "pyxis_0.7.0.efi"]);
        assert_eq!(choose_target(&parts, &slots).unwrap().path, "/dev/sda3");
    }

    #[test]
    fn a_slot_with_no_uki_cannot_start_so_it_goes_first() {
        let parts = [part("/dev/sda2", "pyxis_0.7.1"), part("/dev/sda3", "pyxis_0.7.0")];
        let slots = slots_from_names(["pyxis_0.7.1.efi"]);
        assert_eq!(choose_target(&parts, &slots).unwrap().path, "/dev/sda3");
    }

    #[test]
    fn no_partitions_no_target() {
        assert_eq!(choose_target(&[], &[]), None);
    }
}
