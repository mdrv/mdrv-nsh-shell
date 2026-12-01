//! What UPower says, as the bar reads it: a device's state, and the
//! machine's power as a whole.

use std::time::Duration;

/// Where UPower is on the system bus.
pub const NAME: &str = "org.freedesktop.UPower";
/// The daemon's object: the machine's power, and the devices' list.
pub const PATH: &str = "/org/freedesktop/UPower";
/// The daemon's interface.
pub const DAEMON: &str = "org.freedesktop.UPower";
/// A device's interface.
pub const DEVICE: &str = "org.freedesktop.UPower.Device";
/// Where the devices live.
pub const DEVICES: &str = "/org/freedesktop/UPower/devices";
/// The device UPower sums the batteries into, for a bar to show.
pub const DISPLAY: &str = "/org/freedesktop/UPower/devices/DisplayDevice";

/// A device's charging state, as UPower numbers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    /// UPower does not know.
    #[default]
    Unknown,
    /// Charging.
    Charging,
    /// Discharging.
    Discharging,
    /// Charged, and on the charger.
    FullyCharged,
    /// Charged enough to stop, waiting for the charge to run down.
    PendingCharge,
    /// Waiting for the charger, before discharging.
    PendingDischarge,
    /// Empty.
    Empty,
}

impl State {
    /// The state of UPower's number, or [`State::Unknown`].
    pub fn from_code(code: u32) -> Self {
        match code {
            1 => Self::Charging,
            2 => Self::Discharging,
            3 => Self::FullyCharged,
            4 => Self::PendingCharge,
            5 => Self::PendingDischarge,
            6 => Self::Empty,
            _ => Self::Unknown,
        }
    }

    /// Whether the device draws from the charger.
    pub fn is_charging(self) -> bool {
        matches!(
            self,
            Self::Charging | Self::FullyCharged | Self::PendingCharge
        )
    }
}

/// How close a device is to running out, as UPower judges it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Warning {
    /// UPower does not know.
    #[default]
    Unknown,
    /// Nothing to warn about.
    None,
    /// Discharging.
    Discharging,
    /// Low.
    Low,
    /// Critical.
    Critical,
    /// About to act (suspend, hibernate).
    Action,
}

impl Warning {
    /// The warning of UPower's number, or [`Warning::Unknown`].
    pub fn from_code(code: u32) -> Self {
        match code {
            1 => Self::None,
            2 => Self::Discharging,
            3 => Self::Low,
            4 => Self::Critical,
            5 => Self::Action,
            _ => Self::Unknown,
        }
    }
}

/// What a device is, as UPower sorts them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// UPower does not know.
    #[default]
    Unknown,
    /// A charger (the AC adapter, a USB-C port).
    LinePower,
    /// A battery.
    Battery,
    /// An uninterruptible supply.
    Ups,
    /// Anything else (a mouse, a keyboard, a phone).
    Other,
}

impl Kind {
    /// The kind of UPower's number, or [`Kind::Other`].
    pub fn from_code(code: u32) -> Self {
        match code {
            1 => Self::LinePower,
            2 => Self::Battery,
            3 => Self::Ups,
            0 => Self::Unknown,
            _ => Self::Other,
        }
    }
}

/// One device, as UPower describes it. Times are what UPower guesses
/// from the rate; a rate of zero gives none.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Device {
    /// Where it is on the bus.
    pub path: String,
    /// What it is.
    pub kind: Kind,
    /// Whether it is there.
    pub present: bool,
    /// Its charging state.
    pub state: State,
    /// How full, in percent (0 to 100).
    pub percent: f64,
    /// The energy in it now, in watt-hours.
    pub energy: f64,
    /// The energy it holds when full, in watt-hours.
    pub energy_full: f64,
    /// How fast it fills or drains, in watts.
    pub energy_rate: f64,
    /// How long until it is empty.
    pub time_to_empty: Option<Duration>,
    /// How long until it is full.
    pub time_to_full: Option<Duration>,
    /// How close it is to running out.
    pub warning: Warning,
    /// How much it holds compared to when it was new, in percent.
    pub capacity: Option<f64>,
    /// A charger: whether the power comes through it.
    pub online: bool,
    /// Its model name.
    pub model: String,
    /// Its maker.
    pub vendor: String,
}

impl Device {
    /// An absent device at `path`: what a bar shows nothing for.
    pub fn absent(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            kind: Kind::Unknown,
            present: false,
            state: State::Unknown,
            percent: 0.0,
            energy: 0.0,
            energy_full: 0.0,
            energy_rate: 0.0,
            time_to_empty: None,
            time_to_full: None,
            warning: Warning::Unknown,
            capacity: None,
            online: false,
            model: String::new(),
            vendor: String::new(),
        }
    }

    /// How it charges: on the charger, off it, or nothing (absent or
    /// idle).
    pub fn charging(&self) -> Option<bool> {
        if !self.present {
            return None;
        }
        Some(self.state.is_charging())
    }

    /// The time a bar shows: to full while charging, else to empty.
    pub fn time_left(&self) -> Option<Duration> {
        if self.state.is_charging() {
            self.time_to_full
        } else {
            self.time_to_empty
        }
    }

    /// Present, below a seventh, and not charging: the bar colors it
    /// critical.
    pub fn is_critical(&self) -> bool {
        self.present && self.percent <= 15.0 && !self.state.is_charging()
    }

    /// Present, below a third, and not charging: the bar colors it a
    /// warning.
    pub fn is_warning(&self) -> bool {
        self.present && self.percent <= 30.0 && !self.state.is_charging()
    }
}

/// The machine's power: the source, the lid, and the device a bar shows.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Power {
    /// Whether the machine runs on a battery.
    pub on_battery: bool,
    /// Whether the machine has a lid.
    pub lid_present: bool,
    /// Whether the lid is closed.
    pub lid_closed: bool,
    /// What UPower does when a battery runs out (`Suspend`, `Hibernate`,
    /// `PowerOff` or an empty word).
    pub critical_action: String,
    /// The device UPower sums the batteries into; absent when the
    /// machine has none.
    pub display: Device,
}

impl Default for Power {
    fn default() -> Self {
        Self {
            on_battery: false,
            lid_present: false,
            lid_closed: false,
            critical_action: String::new(),
            display: Device::absent(DISPLAY),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codes_are_the_spec_s() {
        assert_eq!(State::from_code(2), State::Discharging);
        assert_eq!(State::from_code(9), State::Unknown);
        assert!(State::PendingCharge.is_charging());
        assert!(!State::PendingDischarge.is_charging());
        assert_eq!(Warning::from_code(4), Warning::Critical);
        assert_eq!(Kind::from_code(2), Kind::Battery);
        assert_eq!(Kind::from_code(7), Kind::Other);
    }

    #[test]
    fn a_device_judges_itself_as_the_quickshell_bar_did() {
        let mut device = Device::absent(DISPLAY);
        assert_eq!(device.charging(), None);
        assert!(!device.is_critical());
        device.present = true;
        device.state = State::Discharging;
        device.percent = 12.0;
        assert_eq!(device.charging(), Some(false));
        assert!(device.is_critical() && device.is_warning());
        assert_eq!(device.time_left(), None);
        device.state = State::Charging;
        device.time_to_full = Some(Duration::from_secs(90));
        assert_eq!(device.time_left(), Some(Duration::from_secs(90)));
        assert!(!device.is_critical());
        device.percent = 25.0;
        device.state = State::FullyCharged;
        assert!(!device.is_warning());
    }
}
