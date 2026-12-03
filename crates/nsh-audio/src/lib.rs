//! PipeWire's sinks as nsh signals: the sinks, their volumes and
//! mutes, the default one. A card asks, a slider answers.
//!
//! The [`Audio`] face connects on the engine thread and keeps a
//! listener of its own: `pactl subscribe` tells when the sinks move,
//! `pactl list` is asked for their shapes, and the answers become the
//! face's signals. The setters ask `pactl` back on a thread of their
//! own, so the engine never waits for a volume.
//!
//! The bus words are the [`nsh_dbus`] listener's: a daemon gone ends
//! the connection and the wait doubles before it is asked again.

mod audio;
mod decode;
mod listen;
mod model;

pub use audio::Audio;
pub use model::{Sink, Sinks};

#[cfg(feature = "testing")]
pub use audio::testing;
