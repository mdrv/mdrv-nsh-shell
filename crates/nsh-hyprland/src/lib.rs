//! Hyprland for nsh apps: the compositor's workspaces, windows and
//! monitors as signals, its events as they come, and a way to ask it
//! anything.
//!
//! Hyprland talks over two Unix sockets, which this crate speaks directly
//! (no protocol crate): `.socket.sock` answers `hyprctl`'s requests and
//! `.socket2.sock` streams every event. One background thread reads them
//! and keeps a [`State`] current; an app reads it through [`Hyprland`]'s
//! signals, on the engine thread.
//!
//! ```no_run
//! use nsh_core::prelude::*;
//! use nsh_hyprland::Hyprland;
//!
//! #[component]
//! pub fn Bar() -> impl IntoElement {
//!     let hypr = Hyprland::connect().expect("Hyprland started this app");
//!     let title = move || {
//!         hypr.active_window().get().map_or_else(String::new, |w| w.title)
//!     };
//!     view().h(px(36.0)).child(text(title))
//! }
//! ```
//!
//! # Rust
//!
//! [`ipc`] speaks the sockets, [`tracker`] keeps the state, [`event`] and
//! [`model`] are what they pass around.

pub mod error;
pub mod event;
mod hyprland;
pub mod ipc;
pub mod model;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod tracker;

pub use error::Error;
pub use event::Event;
pub use hyprland::{Hyprland, Subscription};
pub use ipc::Sockets;
pub use model::{Client, Monitor, Workspace};
pub use tracker::{State, Tracker};
