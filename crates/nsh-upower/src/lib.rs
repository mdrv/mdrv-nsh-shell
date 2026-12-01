//! UPower as nsh signals: the battery, the lid, and whether the machine
//! runs on a battery, as the daemon reports them on the system bus.
//!
//! Three layers, each tested on its own: [`tracker::Tracker`] is the
//! state machine (pure); the listener follows the bus on a thread of
//! its own and feeds it; [`Upower`] is the signals an app reads, filled
//! on the engine thread. Apps under test use [`testing`].
#![forbid(unsafe_code)]

mod bus;
mod decode;
pub mod error;
pub mod model;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod tracker;
mod upower;

pub use error::Error;
pub use model::{
    DAEMON, DEVICE, DEVICES, DISPLAY, Device, Kind, NAME, PATH, Power, State, Warning,
};
pub use tracker::Tracker;
pub use upower::Upower;
