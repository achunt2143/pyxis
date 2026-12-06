//! Data migrations (Alpha 7, plan §4.5).
//!
//! Ordered steps compiled into echo, run by `echo-daemon --migrate` from
//! `pyxis-migrate.service` before `pyxis-echo.service`, and recorded in
//! `/var/lib/pyxis/migrations.json` as `{"applied": [id, ...]}`.
//!
//! **A step may only add or copy.** After an update the user can roll back to
//! the previous image, which must still read everything on the data
//! partition; it ignores what it doesn't know, so new files and new keys are
//! safe and a rewrite or removal of something it reads is not. Steps must be
//! idempotent too: a crash between a step's work and the record of it runs the
//! step again at the next start.
//!
//! `PYXIS_MIGRATE_ROOT` puts the whole tree (`var/lib/pyxis/...`) under
//! another directory, so tests and a dev run never touch the host.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};

mod m0001_update_dir;

/// Where the record lives, relative to the root.
const STATE_REL: &str = "var/lib/pyxis";
const RECORD_FILE: &str = "migrations.json";

/// What a step is given.
pub struct Ctx {
    /// `<root>/var/lib/pyxis`.
    pub state_dir: PathBuf,
}

pub struct Step {
    /// `NNNN-name`; the order of [`STEPS`] is the order they run in and the
    /// numbers must increase along it (a test checks).
    pub id: &'static str,
    pub run: fn(&Ctx) -> Result<()>,
}

/// Every migration, oldest first. Append only; never edit or reorder one that
/// has shipped.
pub const STEPS: &[Step] = &[Step { id: "0001-update-dir", run: m0001_update_dir::run }];

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
pub struct Record {
    #[serde(default)]
    pub applied: Vec<String>,
}

/// What a run did, for the log line `--migrate` prints.
#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub ran: Vec<String>,
    pub already: usize,
}

/// The device's own tree, or `PYXIS_MIGRATE_ROOT`'s.
pub fn system_root() -> PathBuf {
    std::env::var_os("PYXIS_MIGRATE_ROOT").map(PathBuf::from).unwrap_or_else(|| "/".into())
}

fn read_record(path: &Path) -> Result<Record> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .with_context(|| format!("{} is not a migration record", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Record::default()),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

/// Temp file, fsync, rename: a crash leaves the old record or the new one.
fn write_record(path: &Path, record: &Record) -> Result<()> {
    let dir = path.parent().ok_or_else(|| anyhow!("record path has no parent"))?;
    let tmp = dir.join(format!(".{RECORD_FILE}.tmp"));
    let mut file = fs::File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
    file.write_all(&serde_json::to_vec_pretty(record)?)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))?;
    if let Ok(d) = fs::File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

/// Run every step not yet recorded, in order, recording each as it finishes.
/// The first failure stops the run (later steps may build on it) and is
/// returned; what ran before it stays recorded.
pub fn run_all(root: &Path) -> Result<Report> {
    run_steps(root, STEPS)
}

pub fn run_steps(root: &Path, steps: &[Step]) -> Result<Report> {
    let state_dir = root.join(STATE_REL);
    fs::create_dir_all(&state_dir).with_context(|| format!("creating {}", state_dir.display()))?;
    let record_path = state_dir.join(RECORD_FILE);
    let mut record = read_record(&record_path)?;
    let ctx = Ctx { state_dir };
    let mut report = Report::default();
    for step in steps {
        if record.applied.iter().any(|id| id == step.id) {
            report.already += 1;
            continue;
        }
        (step.run)(&ctx).with_context(|| format!("migration {}", step.id))?;
        record.applied.push(step.id.to_string());
        write_record(&record_path, &record)?;
        report.ran.push(step.id.to_string());
    }
    Ok(report)
}

/// `echo-daemon --migrate`: the exit status of the process.
pub fn run_cli() -> i32 {
    let root = system_root();
    match run_all(&root) {
        Ok(report) => {
            println!(
                "pyxis-migrate: {} applied now ({}), {} already recorded",
                report.ran.len(),
                report.ran.join(", "),
                report.already
            );
            0
        }
        Err(e) => {
            eprintln!("pyxis-migrate: {e:#}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn step_ids_are_numbered_in_order() {
        let mut last = String::new();
        for step in STEPS {
            let (num, name) = step.id.split_once('-').expect("NNNN-name");
            assert_eq!(num.len(), 4, "{}", step.id);
            assert!(num.bytes().all(|b| b.is_ascii_digit()), "{}", step.id);
            assert!(!name.is_empty(), "{}", step.id);
            assert!(step.id > last.as_str(), "{} is out of order", step.id);
            last = step.id.to_string();
        }
    }

    #[test]
    fn a_fresh_root_runs_every_step_once() {
        let root = tempfile::tempdir().unwrap();
        let first = run_all(root.path()).unwrap();
        assert_eq!(first.ran.len(), STEPS.len());
        assert!(root.path().join("var/lib/pyxis/update").is_dir());
        let record = read_record(&root.path().join("var/lib/pyxis/migrations.json")).unwrap();
        assert_eq!(record.applied, STEPS.iter().map(|s| s.id.to_string()).collect::<Vec<_>>());

        let second = run_all(root.path()).unwrap();
        assert_eq!(second, Report { ran: vec![], already: STEPS.len() });
    }

    #[test]
    fn a_step_whose_work_exists_but_is_unrecorded_is_safe_to_rerun() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("var/lib/pyxis/update");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("history.json"), b"{\"entries\":[]}").unwrap();
        run_all(root.path()).unwrap();
        // The step added nothing over what was there and removed nothing.
        assert_eq!(fs::read(dir.join("history.json")).unwrap(), b"{\"entries\":[]}");
    }

    static RAN: AtomicUsize = AtomicUsize::new(0);
    fn counts(_: &Ctx) -> Result<()> {
        RAN.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    fn fails(_: &Ctx) -> Result<()> {
        Err(anyhow!("boom"))
    }

    #[test]
    fn a_failure_stops_the_run_and_keeps_what_ran() {
        let root = tempfile::tempdir().unwrap();
        let steps = [
            Step { id: "0001-a", run: counts },
            Step { id: "0002-b", run: fails },
            Step { id: "0003-c", run: counts },
        ];
        let before = RAN.load(Ordering::SeqCst);
        let err = run_steps(root.path(), &steps).unwrap_err();
        assert!(format!("{err:#}").contains("0002-b"), "{err:#}");
        assert_eq!(RAN.load(Ordering::SeqCst) - before, 1);
        let record = read_record(&root.path().join("var/lib/pyxis/migrations.json")).unwrap();
        assert_eq!(record.applied, vec!["0001-a".to_string()]);
    }

    #[test]
    fn a_damaged_record_is_an_error_not_a_reset() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("var/lib/pyxis");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("migrations.json"), b"not json").unwrap();
        assert!(run_all(root.path()).is_err());
        assert_eq!(fs::read(dir.join("migrations.json")).unwrap(), b"not json");
    }
}
