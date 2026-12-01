//! What goes wrong on a bus, as every service module says it.

/// An error of a bus.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The bus, or a daemon on it, refused or failed.
    #[error(transparent)]
    Bus(#[from] zbus::Error),
    /// A `org.freedesktop.DBus` error.
    #[error(transparent)]
    Fdo(#[from] zbus::fdo::Error),
    /// The bus went away under the listener.
    #[error("the bus went away")]
    BusEnded,
    /// The listener's thread did not start.
    #[error("the listener's thread did not start: {0}")]
    Thread(#[from] std::io::Error),
}

impl Error {
    /// A stable word for the error, for logs and apps that branch on it.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Bus(_) | Self::Fdo(_) => "bus",
            Self::BusEnded => "bus-ended",
            Self::Thread(_) => "thread",
        }
    }
}
