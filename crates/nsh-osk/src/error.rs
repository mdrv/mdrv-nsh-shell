//! The errors of the keyboard.
#![forbid(unsafe_code)]

/// What went wrong with the keyboard.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// There is no Wayland display to connect to: the keyboard types over Wayland's virtual
    /// keyboard protocol, so it needs `WAYLAND_DISPLAY`.
    #[error("no Wayland display: WAYLAND_DISPLAY is not set")]
    NoDisplay,
    /// The compositor does not offer the virtual keyboard protocol, so nothing the keyboard
    /// types would reach an app.
    #[error("the compositor has no virtual keyboard protocol: the keyboard cannot type")]
    NoProtocol,
    /// The connection to the compositor failed or ended, or the compositor refused a request.
    #[error("the compositor: {0}")]
    Wayland(String),
    /// The keymap of the keyboard's keys did not compile: nothing can be typed until the
    /// layout is fixed.
    #[error("the keymap did not compile: {0}")]
    Keymap(String),
    /// The keyboard's own thread did not start.
    #[error("the keyboard's thread did not start: {0}")]
    Thread(#[from] std::io::Error),
}

impl Error {
    /// A stable word for the error, for logs and tests.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoDisplay => "no-display",
            Self::NoProtocol => "no-protocol",
            Self::Wayland(_) => "wayland",
            Self::Keymap(_) => "keymap",
            Self::Thread(_) => "thread",
        }
    }
}
