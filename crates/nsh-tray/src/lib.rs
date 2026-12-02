//! The freedesktop system tray as NSH signals, for a bar.
//!
//! The items are the `StatusNotifierItem` specification's (what
//! applications register with the session bus's watcher) and their menus
//! are `DBusMenu`'s; `system-tray` speaks to them. This crate is what an
//! app reads: the tray's items in the order they came, as a signal, with
//! the icon to show and the menu to open, and the calls back to an item
//! (an activation, a line of its menu).
//!
//! - [`model`]: an item as a bar shows it, and its menu.
//! - [`Tray::connect`]: the items as signals, on the engine thread.
//! - [`testing`]: a fake item on a private bus, for an app's tests (the
//!   crate's `testing` feature).
//!
//! ```no_run
//! use nsh_tray::Tray;
//!
//! # fn main() {
//! let tray = match Tray::connect() {
//!     Ok(tray) => tray,
//!     Err(error) => {
//!         eprintln!("tray: {error}");
//!         return;
//!     }
//! };
//! let items = tray.items();
//! // in a component: `items.get()` each time an item comes or goes
//! # let _ = items;
//! # }
//! ```
#![deny(unsafe_code)]

pub mod error;
pub mod model;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod tray;

pub use error::Error;
pub use model::{Entry, Icon, IconSource, Menu, Status, Toggle, Tooltip, TrayItem};
pub use tray::{Command, Tray, Update};
