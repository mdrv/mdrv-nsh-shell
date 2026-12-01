//! What can go wrong between an app and the compositor.

use std::io;
use std::path::PathBuf;
use std::time::Duration;

/// A request or the event stream failed. [`Error::code`] names the kind.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// `HYPRLAND_INSTANCE_SIGNATURE` is not set: Hyprland did not start
    /// this process, and no instance was named.
    #[error("Hyprland's instance signature is not set: Hyprland did not start this process")]
    NoInstance,
    /// `XDG_RUNTIME_DIR` is not set, so the instance's directory cannot
    /// be found.
    #[error("XDG_RUNTIME_DIR is not set")]
    NoRuntimeDir,
    /// No instance has its sockets there.
    #[error("Hyprland is not listening at {path}")]
    NotFound {
        /// The directory (or socket) that was looked at.
        path: PathBuf,
    },
    /// The compositor's socket did not take the connection.
    #[error("cannot connect to Hyprland's socket {path}: {source}")]
    Connect {
        /// The socket.
        path: PathBuf,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// The compositor did not answer in time.
    #[error("Hyprland did not answer `{command}` within {timeout:?}")]
    Timeout {
        /// The request.
        command: String,
        /// How long it waited.
        timeout: Duration,
    },
    /// The answer to a `j/` request is not the JSON the request documents.
    #[error("Hyprland's answer to `{command}` is not the expected JSON: {source}")]
    BadJson {
        /// The request without its `j/`.
        command: String,
        /// Why.
        #[source]
        source: serde_json::Error,
    },
    /// The compositor refused a command, with its reason.
    #[error("Hyprland refused `{command}`: {reply}")]
    Refused {
        /// The request.
        command: String,
        /// What the compositor answered instead of `ok`.
        reply: String,
    },
    /// A request is one line, without NUL.
    #[error("`{command}` is not a request: one line, no NUL")]
    BadRequest {
        /// What was asked.
        command: String,
    },
    /// The event stream ended: the compositor stopped, or restarted.
    #[error("Hyprland closed its event stream")]
    Closed,
    /// The task that asked the compositor was cancelled before it answered.
    #[error("the task asking Hyprland `{command}` was cancelled")]
    Cancelled {
        /// The request.
        command: String,
    },
    /// Reading or writing a socket failed.
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl Error {
    /// A stable name for the kind of failure: `no-instance`,
    /// `no-runtime-dir`, `not-found`, `connect`, `timeout`, `bad-json`,
    /// `refused`, `bad-request`, `closed`, `cancelled` or `io`.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoInstance => "no-instance",
            Self::NoRuntimeDir => "no-runtime-dir",
            Self::NotFound { .. } => "not-found",
            Self::Connect { .. } => "connect",
            Self::Timeout { .. } => "timeout",
            Self::BadJson { .. } => "bad-json",
            Self::Refused { .. } => "refused",
            Self::BadRequest { .. } => "bad-request",
            Self::Closed => "closed",
            Self::Cancelled { .. } => "cancelled",
            Self::Io(_) => "io",
        }
    }
}
