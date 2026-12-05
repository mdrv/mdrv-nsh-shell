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
//! The box lists one *source* at a time ([`source`]): the applications
//! ([`apps`]) by default; the compositor's open windows
//! ([`windows`]) by `mdrv-launch toggle windows`; and every menu of the
//! settings file ([`menus`]) — rows written there, or the lines a command
//! lists, run through a line of the settings when picked — by
//! `mdrv-launch toggle <menu>`. A `/` typed first swaps the rows for the
//! sources themselves, and naming one switches to it; Backspace on an
//! empty line comes back to the applications.
//!
//! While the keys hold a row that shows something — a menu row's
//! picture, an entry's or a window's theme icon — it draws in a window
//! of its own across the corner, at the box's height (`preview: false`
//! puts that window away).
//!
//! `shell` owns the state, `config` the settings file
//! (`~/.config/mdrv-launch/config.ts`), `ui` the look, and `ipc` the
//! command socket (`mdrv-launch toggle`).

#[native_module("mdrv-launch/native")]
fn native(registry: &mut Registry) {
    registry.register::<Launch>();
}

use nsh_core::prelude::*;

pub mod apps;
pub mod config;
pub mod ipc;
mod menus;
mod shell;
mod source;
mod ui;
mod windows;

pub use shell::Launch;

/// The directories the settings let the preview read pictures from
/// (`preview_roots`), read once here: the launcher's read grant when it
/// starts. A change of them waits for the launcher to start again.
pub fn preview_roots() -> Vec<String> {
    config::path()
        .map(|path| {
            config::read(&path)
                .map(|found| found.preview_roots)
                .unwrap_or_default()
        })
        .unwrap_or_default()
}
