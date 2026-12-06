//! The shell's first paint, as a file.
//!
//! `pyxis-health-check.service` (Alpha 7, boot counting) blesses a new system
//! image only once the desktop is actually up. Echo and Evo answering is
//! checkable from outside; "Bloom has drawn something" is not, since only the
//! compositor sees a buffer arrive. So the first time a *trusted* `bloom`
//! toplevel (never an app calling itself that, see `WindowElement::is_shell`)
//! commits a buffer, Evo writes `/run/pyxis/shell-first-paint`. The file is
//! cleared at Evo's start so a restarted compositor can't pass on the previous
//! run's paint, and written again by the next first commit.
//!
//! Contents are the epoch milliseconds, for a human reading it; the health
//! check only tests that the file exists.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) const MARKER: &str = "/run/pyxis/shell-first-paint";

static DONE: AtomicBool = AtomicBool::new(false);

fn marker_path() -> PathBuf {
    std::env::var_os("PYXIS_FIRST_PAINT_FILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(MARKER))
}

/// Forget an earlier run's marker. Called once at start-up.
pub fn reset() {
    DONE.store(false, Ordering::Relaxed);
    let _ = std::fs::remove_file(marker_path());
}

/// Record that the shell has painted. Cheap after the first call.
pub(crate) fn note_shell_commit() {
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    let path = marker_path();
    match write_marker(&path) {
        Ok(()) => tracing::info!("shell first paint: wrote {}", path.display()),
        Err(error) => {
            // Try again at the next commit rather than failing the health
            // check for good over a transient error.
            DONE.store(false, Ordering::Relaxed);
            tracing::warn!("shell first paint: cannot write {}: {error}", path.display());
        }
    }
}

fn write_marker(path: &Path) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    // Written whole and renamed, so a reader never sees an empty file.
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, format!("{ms}\n"))?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_is_written_once_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("run/pyxis/shell-first-paint");
        write_marker(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.trim().parse::<u128>().unwrap() > 0);
        assert!(!path.with_extension("tmp").exists());
    }
}
