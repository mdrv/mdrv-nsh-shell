//! An on-screen keyboard for nsh apps.
//!
//! The keyboard is four layers, each of which can be taken on its own:
//!
//! - [`layout`]: the keys, page by page: what each shows and what it types.
//! - [`keymap`]: the keymap the compositor reads, with a keycode per key.
//! - [`input`]: the keyboard's hand, which turns a touch into the device's events, in
//!   order (the shift latch, the key that repeats).
//! - [`Osk`]: the keyboard as the app sees it, with what to draw as signals.
//!
//! The keys reach the apps through the compositor's virtual keyboard protocol, so they
//! arrive as from a hardware keyboard and whatever input method the desktop runs sees
//! them too. An app draws the keys of [`Layout`] in a window of its own (over layer shell,
//! above the strip), and gives every touch to [`Osk::press`].
#![forbid(unsafe_code)]

pub mod error;
pub mod input;
pub mod keymap;
pub mod layout;
mod osk;
#[cfg(target_os = "linux")]
mod wayland;

#[cfg(any(test, feature = "testing"))]
pub use osk::testing;

pub use error::Error;
pub use input::{Event, Input, REPEAT_DELAY, REPEAT_EVERY};
pub use keymap::{Keymap, Mod};
pub use layout::{Action, Key, Kind, Layout, Output, Page, Row};
pub use osk::{Osk, Wire};
