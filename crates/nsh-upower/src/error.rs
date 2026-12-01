//! What goes wrong between a bar and UPower.

/// An error of [`crate::Upower`].
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The system bus, or the daemon, refused, failed or went away.
    #[error(transparent)]
    Bus(#[from] nsh_dbus::Error),
    /// The listener's thread did not start.
    #[error("the listener's thread did not start: {0}")]
    Thread(#[from] std::io::Error),
    /// The owner that asked is gone.
    #[error("cancelled: the owner that asked is gone")]
    Cancelled,
    /// A property is of a type the spec does not say.
    #[error("{device}: {property} is not of its type")]
    BadProperty {
        /// The device, as UPower paths it.
        device: String,
        /// The property.
        property: String,
    },
}

impl Error {
    /// A stable word for the error, for logs and apps that branch on it.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Bus(error) => error.code(),
            Self::Thread(_) => "thread",
            Self::Cancelled => "cancelled",
            Self::BadProperty { .. } => "bad-property",
        }
    }
}
