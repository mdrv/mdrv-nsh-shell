//! The bar: a touch-friendly strip along the bottom edge of every screen
//! on Hyprland, in Rust only, and an on-screen keyboard above it. The strip
//! shows the workspaces, the active window, the media, the tray, the
//! battery and the clock; memory is to come.
//!
//! `shell` owns the strip's windows, `osk` the keyboard's, `modules` what
//! the strip shows, and `ui` the look every module composes.

#[native_module("mdrv-bar/native")]
fn native(registry: &mut Registry) {
    registry.register::<Bar>();
}

use nsh_core::prelude::*;

pub mod config;
pub mod ipc;
mod modules;
mod osk;
mod shell;
mod ui;

pub use shell::Bar;
