//! Where Echo's and Evo's logs go: to stdout (`/var/log/echo.log` and
//! `evo.log`, by their units), from a thread of their own.
//!
//! A write to a log on a slow disk can wait seconds for the disk, and these
//! two write from the threads that answer calls and draw frames. On a USB
//! stick that held up everything that asked Echo for something (2026-12-26:
//! waits of 831 ms while apps opened, 4 ms without the log). So a line is
//! queued and never waited for. When the disk falls that far behind, lines are
//! dropped and the log says how many.
//!
//! Development images log at `debug`, which the serial suites read; others at
//! `info`. `PYXIS_LOG` (error, warn, info, debug, trace) overrides both.

use std::fs::File;
use std::io::{self, Write};
use std::os::fd::AsFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use tracing::Level;

/// Lines waiting for the disk before new ones are dropped.
const QUEUE: usize = 8192;
/// A log this big is moved to `<name>.old` and started again.
const MAX_BYTES: u64 = 16 * 1024 * 1024;

enum Item {
    Line(Vec<u8>),
    Flush(SyncSender<()>),
}

#[derive(Clone)]
struct Queue {
    tx: SyncSender<Item>,
    dropped: Arc<AtomicU64>,
}

impl Write for Queue {
    // The formatter hands over one whole line per call.
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        if let Err(TrySendError::Full(_)) = self.tx.try_send(Item::Line(line.to_vec())) {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
        Ok(line.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

static LOG: OnceLock<Queue> = OnceLock::new();

/// Start logging. Call once, first thing in `main`.
pub fn init() {
    let (tx, rx) = sync_channel(QUEUE);
    let queue = Queue { tx, dropped: Arc::default() };
    let dropped = queue.dropped.clone();
    let out = io::stdout().as_fd().try_clone_to_owned().map(File::from);
    // Only a file grows without end, and only a file can be started again.
    let path = std::fs::read_link("/proc/self/fd/1").ok().filter(|p| p.starts_with("/var/log"));
    if let Ok(out) = out {
        let _ = std::thread::Builder::new()
            .name("log".into())
            .spawn(move || drain(&rx, &out, path.as_deref(), &dropped, MAX_BYTES));
    }
    let _ = LOG.set(queue.clone());
    tracing_subscriber::fmt()
        .with_max_level(level(std::env::var("PYXIS_LOG").ok().as_deref(), Path::new("/etc/pyxis/dev-image").exists()))
        .with_ansi(false)
        .with_writer(move || queue.clone())
        .init();
}

/// Wait, briefly, for what has been logged to be written: a crash is about to
/// end the process.
pub fn flush() {
    let Some(queue) = LOG.get() else { return };
    let (tx, rx) = sync_channel(1);
    if queue.tx.try_send(Item::Flush(tx)).is_ok() {
        let _ = rx.recv_timeout(Duration::from_millis(500));
    }
}

fn level(asked: Option<&str>, dev_image: bool) -> Level {
    asked
        .and_then(|l| l.parse().ok())
        .unwrap_or(if dev_image { Level::DEBUG } else { Level::INFO })
}

fn drain(rx: &Receiver<Item>, mut out: &File, path: Option<&Path>, dropped: &AtomicU64, max: u64) {
    let mut size = out.metadata().map(|m| m.len()).unwrap_or(0);
    while let Ok(item) = rx.recv() {
        let line = match item {
            Item::Line(line) => line,
            Item::Flush(done) => {
                let _ = done.send(());
                continue;
            }
        };
        let _ = out.write_all(&line);
        size += line.len() as u64;
        let lost = dropped.swap(0, Ordering::Relaxed);
        if lost > 0 {
            let _ = writeln!(out, "WARN log: {lost} lines dropped, the disk was too slow");
        }
        if let Some(path) = path.filter(|_| size > max) {
            // Copied, not renamed: the unit and the apps Echo starts hold this
            // same file open.
            let mut old = PathBuf::from(path).into_os_string();
            old.push(".old");
            let _ = std::fs::copy(path, old);
            let _ = out.set_len(0);
            size = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_follows_the_image_unless_asked() {
        assert_eq!(level(None, true), Level::DEBUG);
        assert_eq!(level(None, false), Level::INFO);
        assert_eq!(level(Some("warn"), true), Level::WARN);
        assert_eq!(level(Some("nonsense"), false), Level::INFO);
    }

    #[test]
    fn a_full_queue_drops_and_never_waits() {
        let (tx, rx) = sync_channel(2);
        let mut queue = Queue { tx, dropped: Arc::default() };
        for _ in 0..5 {
            queue.write_all(b"line\n").unwrap();
        }
        assert_eq!(queue.dropped.load(Ordering::Relaxed), 3);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("echo.log");
        let out = File::options().append(true).create(true).open(&path).unwrap();
        let dropped = queue.dropped.clone();
        drop(queue);
        drain(&rx, &out, Some(&path), &dropped, MAX_BYTES);
        let log = std::fs::read_to_string(&path).unwrap();
        assert_eq!(log.matches("line\n").count(), 2);
        assert!(log.contains("3 lines dropped"));
    }

    #[test]
    fn a_big_log_is_started_again_and_the_last_one_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("echo.log");
        let out = File::options().append(true).create(true).open(&path).unwrap();
        let (tx, rx) = sync_channel(9);
        for line in ["one\n", "two\n", "three\n"] {
            tx.send(Item::Line(line.into())).unwrap();
        }
        drop(tx);
        drain(&rx, &out, Some(&path), &AtomicU64::new(0), 6);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "three\n");
        assert_eq!(std::fs::read_to_string(dir.path().join("echo.log.old")).unwrap(), "one\ntwo\n");
    }
}
