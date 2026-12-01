//! MPRIS, the session bus's media player interface, as nsh signals.
//!
//! [`Mpris::connect`] on the engine thread gives the players on the bus
//! ([`Mpris::players`], [`Mpris::active_player`]) as signals and the
//! calls a bar makes on them ([`Mpris::play_pause`], [`Mpris::next`],
//! ...). A listener thread of its own follows the bus; the engine thread
//! hears it through a channel, and sets the signals there.
//!
//! Three layers, each testable without the next: [`tracker::Tracker`]
//! keeps the players from what the bus says (pure state), the listener
//! reads the bus, and [`Mpris`] binds the two to nsh's reactive graph.
//! Apps under test use [`testing`]: a player on a private bus.

pub mod error;
pub mod model;
pub mod tracker;

mod bus;
mod decode;
mod mpris;

#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use error::Error;
pub use model::{Abilities, LoopStatus, Metadata, PATH, PLAYER, PREFIX, Playback, Player, ROOT};
pub use mpris::Mpris;
pub use tracker::Tracker;
