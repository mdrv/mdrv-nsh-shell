//! The tray's errors.

/// What went wrong with the tray.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The tray's client refused or failed: no session bus, a name it
    /// could not take.
    #[error(transparent)]
    Tray(#[from] system_tray::error::Error),
    /// The bus went away.
    #[error("the bus went away")]
    BusEnded,
    /// The listener's thread did not start: {0}
    #[error("the listener's thread did not start: {0}")]
    Thread(#[from] std::io::Error),
    /// No item of the tray is at this address.
    #[error("{0} is not on the tray")]
    NoItem(String),
}

impl Error {
    /// Its code, a stable word an app can match.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Tray(_) => "tray",
            Self::BusEnded => "bus-ended",
            Self::Thread(_) => "thread",
            Self::NoItem(_) => "no-item",
        }
    }
}
