//! 0001-update-dir: the update service's state directory.
//!
//! `/var/lib/pyxis/update/` holds `history.json`, the pending-update note and
//! the health files `pyxis-health-check.service` writes (`health/`). Creating
//! it is an addition only, and creating a directory that exists is a no-op.

use std::fs;

use anyhow::{Context, Result};

use super::Ctx;

pub fn run(ctx: &Ctx) -> Result<()> {
    let health = ctx.state_dir.join("update").join("health");
    fs::create_dir_all(&health).with_context(|| format!("creating {}", health.display()))
}
