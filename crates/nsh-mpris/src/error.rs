//! What goes wrong asking MPRIS.
//!
//! Every error has a [`Error::code`], a stable word for logs and tests.

/// An MPRIS failure.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// No session bus to talk on: no address, or one that connects to
    /// nothing.
    #[error("no session bus: {0}")]
    NoSessionBus(String),
    /// The bus refused, broke, or the player answered an error.
    #[error(transparent)]
    Bus(#[from] zbus::Error),
    /// `org.freedesktop.DBus` answered an error (no such name, ...).
    #[error(transparent)]
    Fdo(#[from] zbus::fdo::Error),
    /// The listener's thread did not start.
    #[error("the listener's thread did not start: {0}")]
    Thread(#[from] std::io::Error),
    /// The bus went away under the listener.
    #[error("the session bus went away")]
    BusEnded,
    /// The player answered the call with an error.
    #[error("{player} refused {method}")]
    Refused {
        /// The player's bus name.
        player: String,
        /// The method.
        method: String,
    },
    /// The player left the bus before the call.
    #[error("{player} is gone")]
    PlayerGone {
        /// The player's bus name.
        player: String,
    },
    /// A property came with a value the spec does not allow.
    #[error("{player}'s {property} is not a value the spec allows")]
    BadProperty {
        /// The player's bus name.
        player: String,
        /// The property.
        property: String,
    },
    /// The engine ended before the call did.
    #[error("cancelled")]
    Cancelled,
}

impl Error {
    /// A stable word for logs and tests.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoSessionBus(_) => "no-session-bus",
            Self::Bus(_) => "bus",
            Self::Fdo(_) => "bus",
            Self::Thread(_) => "thread",
            Self::BusEnded => "bus-ended",
            Self::Refused { .. } => "refused",
            Self::PlayerGone { .. } => "player-gone",
            Self::BadProperty { .. } => "bad-property",
            Self::Cancelled => "cancelled",
        }
    }
}
