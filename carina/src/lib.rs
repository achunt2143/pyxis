//! Carina, "Pyxis Recovery": a small system, its own UKI, that starts when
//! Pyxis will not (or when the user asks) and offers a short menu of ways to
//! get back: start the other version, reset keeping files, erase, check the
//! disk, copy files to USB, reinstall from USB, read logs, open a shell.
//!
//! Layout:
//! - [`backend`]: the `Backend` trait, one method per action.
//! - [`machine`]: the menu as a state machine over a `Backend`, with every
//!   rule and refusal. No I/O of its own.
//! - [`fake`] / [`real`]: a scripted backend (tests, `--fake` previews) and the
//!   one that runs `bootctl`, `e2fsck` and friends.
//! - [`hub`]: runs a machine on a thread so several screens can drive it.
//! - [`text`]: the numbered serial-console renderer (the harness uses it).
//! - [`identity`]: Pyxis's colours, corners and type, with contract tests.
//! - `ui` (feature `ui`): the Slint window; feature `kms` builds it for
//!   linuxkms, the recovery image's display.
//!
//! Contract: docs/internal/pyxis-install-update-recovery-plan.md §6.

pub mod backend;
pub mod fake;
pub mod hub;
pub mod identity;
pub mod machine;
pub mod real;
pub mod text;
#[cfg(feature = "ui")]
pub mod ui;
