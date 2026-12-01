//! The state machine behind the signals: what the daemon and its
//! devices said last, kept whole across the signals that change parts
//! of it. Pure: the listener feeds it, the signals read it.

use std::collections::HashMap;

use nsh_dbus::Changed;
use zbus::zvariant::OwnedValue;

use crate::decode;
use crate::model::{DAEMON, DEVICE, DISPLAY, Device, PATH, Power};

/// What the daemon said, last.
#[derive(Debug, Default, PartialEq)]
pub struct Tracker {
    power: Power,
    devices: Vec<Device>,
}

impl Tracker {
    /// Nothing yet: no battery, on the charger.
    pub fn new() -> Self {
        Self::default()
    }

    /// The machine's power, as known.
    pub fn power(&self) -> &Power {
        &self.power
    }

    /// Takes the daemon's properties.
    pub fn daemon(&mut self, properties: &HashMap<String, OwnedValue>) -> bool {
        let mut known = false;
        for (property, value) in properties {
            known |= decode::set_daemon(&mut self.power, property, value);
        }
        known
    }

    /// Takes what UPower does when a battery runs out.
    pub fn critical_action(&mut self, action: String) -> bool {
        if self.power.critical_action == action {
            return false;
        }
        self.power.critical_action = action;
        true
    }

    /// Takes a device whole: the display device is the one the bar
    /// shows; the others are kept by path for the ones that ask.
    pub fn device(&mut self, device: Device) -> bool {
        if device.path == DISPLAY {
            if self.power.display == device {
                return false;
            }
            self.power.display = device;
            return true;
        }
        match self
            .devices
            .iter_mut()
            .find(|known| known.path == device.path)
        {
            Some(known) => {
                if *known == device {
                    return false;
                }
                *known = device;
            }
            None => {
                self.devices.push(device);
                self.devices.sort_by(|a, b| a.path.cmp(&b.path));
            }
        }
        true
    }

    /// Applies one `PropertiesChanged`: of the daemon, or of a device
    /// the tracker knows (one it does not is not a change).
    pub fn changed(&mut self, changed: &Changed) -> bool {
        if changed.interface == DAEMON && changed.path == PATH {
            let before = self.power.clone();
            for (property, value) in &changed.changed {
                decode::set_daemon(&mut self.power, property, value);
            }
            return self.power != before;
        }
        if changed.interface != DEVICE {
            return false;
        }
        let device = if changed.path == DISPLAY {
            &mut self.power.display
        } else {
            let Some(device) = self
                .devices
                .iter_mut()
                .find(|known| known.path == changed.path)
            else {
                return false;
            };
            device
        };
        let before = device.clone();
        for (property, value) in &changed.changed {
            decode::set(device, property, value);
        }
        *device != before
    }

    /// Forgets a device that went; the display device, when it goes, is
    /// absent.
    pub fn removed(&mut self, path: &str) -> bool {
        if path == DISPLAY {
            if !self.power.display.present {
                return false;
            }
            self.power.display = Device::absent(DISPLAY);
            return true;
        }
        let before = self.devices.len();
        self.devices.retain(|known| known.path != path);
        before != self.devices.len()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use zbus::zvariant::Value;

    use super::*;
    use crate::model::{State, Warning};

    fn changed(path: &str, interface: &str, entries: &[(&str, Value<'static>)]) -> Changed {
        Changed {
            path: path.to_owned(),
            interface: interface.to_owned(),
            changed: entries
                .iter()
                .map(|(key, value)| ((*key).to_owned(), value.clone().try_to_owned().unwrap()))
                .collect(),
            invalidated: Vec::new(),
        }
    }

    fn display(state: u32, percent: f64) -> Device {
        let mut device = Device::absent(DISPLAY);
        device.kind = crate::model::Kind::Battery;
        device.present = true;
        device.state = State::from_code(state);
        device.percent = percent;
        device
    }

    #[test]
    fn the_display_device_follows_the_signals_and_the_daemon_its() {
        let mut tracker = Tracker::new();
        assert!(!tracker.power().display.present);
        assert!(tracker.device(display(2, 54.0)));
        assert!(
            !tracker.device(display(2, 54.0)),
            "the same twice is no change"
        );
        assert_eq!(tracker.power().display.percent, 54.0);

        assert!(tracker.changed(&changed(
            DISPLAY,
            DEVICE,
            &[
                ("Percentage", Value::from(53.4_f64)),
                ("State", Value::from(1_u32)),
                ("TimeToFull", Value::from(3600_i64)),
                ("WarningLevel", Value::from(1_u32)),
            ],
        )));
        let display = &tracker.power().display;
        assert_eq!(display.percent, 53.4);
        assert_eq!(display.state, State::Charging);
        assert_eq!(display.time_left(), Some(Duration::from_secs(3600)));
        assert_eq!(display.warning, Warning::None);
        assert!(!tracker.changed(&changed(
            DISPLAY,
            DEVICE,
            &[("IconName", Value::from("battery-good-symbolic"))],
        )));

        assert!(tracker.changed(&changed(PATH, DAEMON, &[("OnBattery", Value::from(true))],)));
        assert!(tracker.power().on_battery);
        assert!(!tracker.changed(&changed(
            PATH,
            "org.freedesktop.DBus",
            &[("OnBattery", Value::from(false))],
        )));
        assert!(tracker.removed(DISPLAY));
        assert!(!tracker.power().display.present);
        assert!(!tracker.removed(DISPLAY));
    }

    #[test]
    fn other_devices_are_kept_by_path_and_a_stranger_is_no_change() {
        let battery = "/org/freedesktop/UPower/devices/battery_BAT0";
        let mut tracker = Tracker::new();
        tracker.device(display(3, 100.0));
        let mut bat = Device::absent(battery);
        bat.present = true;
        assert!(tracker.device(bat.clone()));
        assert!(!tracker.device(bat));
        assert!(tracker.changed(&changed(
            battery,
            DEVICE,
            &[("Percentage", Value::from(99.0_f64))],
        )));
        assert!(!tracker.changed(&changed(
            "/org/freedesktop/UPower/devices/battery_BAT9",
            DEVICE,
            &[("Percentage", Value::from(1.0_f64))],
        )));
        assert!(tracker.removed(battery));
        assert!(!tracker.removed(battery));
    }
}
