//! The bar: a touch-friendly strip along the bottom edge of every screen
//! on Hyprland, in Rust only. It shows the workspaces, the active window
//! and the clock; media, battery, memory and the tray are to come.
//!
//! `shell` owns its windows, `modules` what the strip shows, and `ui` the
//! look every module composes.

#[native_module("mdrv-bar/native")]
fn native(registry: &mut Registry) {
    registry.register::<Bar>();
}

use nsh_core::prelude::*;

pub mod ipc;
mod modules;
mod shell;
mod ui;

pub use shell::Bar;
