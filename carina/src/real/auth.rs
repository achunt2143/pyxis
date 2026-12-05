//! Checking the session user's password against a shadow file, with a rate
//! limit, the way `echo/src/services/session.rs` does for the lock screen
//! (libxcrypt's `crypt_r`, constant-time compare, five tries then 30 s
//! doubling to 15 min). No PAM: the recovery image has none.
//!
//! The limit's state lives in a file under `/run/carina` so restarting the
//! menu (which the shell does) doesn't reset it. A reboot does; physical
//! access already beats this until disk encryption (alpha 12).

use std::{
    ffi::{CStr, CString},
    fs,
    os::raw::{c_char, c_void},
    path::Path,
};

use serde::{Deserialize, Serialize};

pub const MAX_FREE_TRIES: u32 = 5;
const FIRST_WAIT_SECS: u64 = 30;
const MAX_WAIT_SECS: u64 = 15 * 60;

#[link(name = "crypt")]
extern "C" {
    fn crypt_r(phrase: *const c_char, setting: *const c_char, data: *mut c_void) -> *mut c_char;
}

/// `sizeof(struct crypt_data)` in libxcrypt: "exactly 32768 bytes".
const CRYPT_DATA_SIZE: usize = 32768;

fn crypt(phrase: &str, setting: &str) -> Option<String> {
    let phrase = CString::new(phrase).ok()?;
    let setting = CString::new(setting).ok()?;
    let mut data = vec![0u8; CRYPT_DATA_SIZE];
    // SAFETY: both strings are NUL-terminated and outlive the call; `data` is
    // a zeroed buffer of the struct's size used by this call alone; a non-null
    // answer points into `data`.
    let hashed = unsafe {
        let out = crypt_r(phrase.as_ptr(), setting.as_ptr(), data.as_mut_ptr().cast());
        (!out.is_null()).then(|| CStr::from_ptr(out).to_string_lossy().into_owned())
    };
    data.fill(0);
    std::hint::black_box(&data);
    hashed.filter(|h| !h.starts_with('*'))
}

/// Whether `password` hashes to the shadow field `hash`.
pub fn verify_password(hash: &str, password: &str) -> bool {
    match crypt(password, hash) {
        Some(candidate) => constant_time_eq(candidate.as_bytes(), hash.as_bytes()),
        None => false,
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}

/// A SHA-512 crypt hash with a fixed salt, for tests.
#[cfg(test)]
pub fn hash_for_tests(password: &str) -> String {
    crypt(password, "$6$carinatestsalt$").expect("libcrypt can hash")
}

/// The shadow field for `user` in `shadow` text, if there is a line for them.
pub fn shadow_hash<'a>(shadow: &'a str, user: &str) -> Option<&'a str> {
    shadow.lines().find_map(|l| {
        let mut f = l.split(':');
        (f.next()? == user).then(|| f.next()).flatten()
    })
}

/// An account with `*`, `!` (locked) or nothing has no password to check.
pub fn hash_is_set(hash: &str) -> bool {
    !hash.is_empty() && !hash.starts_with('*') && !hash.starts_with('!')
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limiter {
    pub fails: u32,
    pub wait_until_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attempt {
    Passed,
    Wrong { attempts_left: u32 },
    Wait { seconds: u64 },
}

impl Limiter {
    /// Tries `verify` unless a cool-down is running (then it is not called:
    /// even the right password waits).
    pub fn attempt(&mut self, now_ms: u64, verify: impl FnOnce() -> bool) -> Attempt {
        if now_ms < self.wait_until_ms {
            return Attempt::Wait { seconds: (self.wait_until_ms - now_ms).div_ceil(1000) };
        }
        if verify() {
            *self = Limiter::default();
            return Attempt::Passed;
        }
        self.fails += 1;
        if self.fails >= MAX_FREE_TRIES {
            let doublings = (self.fails - MAX_FREE_TRIES).min(10);
            let wait = (FIRST_WAIT_SECS << doublings).min(MAX_WAIT_SECS);
            self.wait_until_ms = now_ms + wait * 1000;
            Attempt::Wait { seconds: wait }
        } else {
            Attempt::Wrong { attempts_left: MAX_FREE_TRIES - self.fails }
        }
    }

    /// Loads the saved state; a missing or damaged file is a fresh start.
    pub fn load(path: &Path) -> Limiter {
        fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) {
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("tmp");
        if fs::write(&tmp, serde_json::to_vec(self).unwrap_or_default()).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crypt_accepts_the_right_password_and_nothing_else() {
        let h = hash_for_tests("pyxis");
        assert!(h.starts_with("$6$"));
        assert!(verify_password(&h, "pyxis"));
        assert!(!verify_password(&h, "Pyxis"));
        assert!(!verify_password(&h, ""));
        assert!(!verify_password("!$6$x$y", "pyxis"));
        assert!(!verify_password("*", "pyxis"));
        assert!(!verify_password("", ""));
    }

    #[test]
    fn shadow_lookup_finds_the_users_field() {
        let sh = "root:*:19000:0:99999:7:::\ngeckouser:$6$s$h:19000:0:99999:7:::\n";
        assert_eq!(shadow_hash(sh, "geckouser"), Some("$6$s$h"));
        assert_eq!(shadow_hash(sh, "root"), Some("*"));
        assert_eq!(shadow_hash(sh, "nobody"), None);
        assert_eq!(shadow_hash("geckouserx:abc::\n", "geckouser"), None);
    }

    #[test]
    fn only_a_real_hash_counts_as_a_password() {
        assert!(hash_is_set("$6$s$h"));
        for h in ["", "*", "!", "!$6$s$h", "!!"] {
            assert!(!hash_is_set(h), "{h:?}");
        }
    }

    #[test]
    fn five_wrong_tries_then_a_wait_that_doubles() {
        let mut l = Limiter::default();
        for left in (1..MAX_FREE_TRIES).rev() {
            assert_eq!(l.attempt(0, || false), Attempt::Wrong { attempts_left: left });
        }
        assert_eq!(l.attempt(0, || false), Attempt::Wait { seconds: 30 });
        // During the wait even the right password waits, and isn't checked.
        let mut checked = false;
        assert_eq!(l.attempt(10_000, || { checked = true; true }), Attempt::Wait { seconds: 20 });
        assert!(!checked);
        // After it, one wrong try costs a longer wait.
        assert_eq!(l.attempt(30_000, || false), Attempt::Wait { seconds: 60 });
        assert_eq!(l.attempt(30_000 + 60_000, || false), Attempt::Wait { seconds: 120 });
        // And the right password gets in and clears the slate.
        assert_eq!(l.attempt(30_000 + 60_000 + 120_000, || true), Attempt::Passed);
        assert_eq!(l, Limiter::default());
    }

    #[test]
    fn the_wait_stops_growing_at_fifteen_minutes() {
        let mut l = Limiter { fails: 40, wait_until_ms: 0 };
        assert_eq!(l.attempt(1, || false), Attempt::Wait { seconds: 900 });
    }

    #[test]
    fn the_limit_survives_a_restart_of_the_menu() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("run/auth-limits.json");
        let mut l = Limiter::load(&path);
        for _ in 0..5 {
            l.attempt(1000, || false);
        }
        l.save(&path);
        let mut again = Limiter::load(&path);
        assert_eq!(again.attempt(2000, || true), Attempt::Wait { seconds: 29 });
    }

    #[test]
    fn a_damaged_state_file_is_a_fresh_start() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("l.json");
        fs::write(&path, "not json").unwrap();
        assert_eq!(Limiter::load(&path), Limiter::default());
        assert_eq!(Limiter::load(&dir.path().join("absent")), Limiter::default());
    }
}
