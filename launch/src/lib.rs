//! The launcher: a small text-only run box tucked in a corner of the
//! screen (the bottom right unless the settings say otherwise), the way
//! `tofi` was but without losing the screen's middle. It lists the
//! desktop's applications as text alone — no icons — filters them as one
//! types, and runs the chosen one.
//!
//! While its window is open the keyboard is the launcher's alone
//! (layer-shell `keyboard: exclusive`): typing goes to the query, Up and
//! Down move the highlight, Return runs, Escape puts it away, and the
//! compositor's own bind (`super+p` → `mdrv-launch toggle`) closes it
//! again. Left alone it closes itself after a moment of no typing (five
//! seconds unless the settings say otherwise).
//!
//! `shell` owns the window, `config` the settings file
//! (`~/.config/mdrv-launch/config.ts`), `apps` the desktop entries, `ui`
//! the look, and `ipc` the command socket (`mdrv-launch toggle`).

#[native_module("mdrv-launch/native")]
fn native(registry: &mut Registry) {
    registry.register::<Launch>();
}

use nsh_core::prelude::*;

pub mod apps;
pub mod config;
pub mod ipc;
mod shell;
mod ui;

pub use shell::Launch;
