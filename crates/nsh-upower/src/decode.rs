//! The reading of UPower's properties into the model. A value of the
//! wrong type is left out (the model keeps what it had); the daemon's
//! idea of a type is not law.

use std::collections::HashMap;

use nsh_dbus::decode;
use zbus::zvariant::OwnedValue;

use crate::model::{Device, Kind, Power, State, Warning};

/// The device at `path`, from everything it says.
pub(crate) fn device(path: &str, properties: &HashMap<String, OwnedValue>) -> Device {
    let mut device = Device::absent(path);
    for (property, value) in properties {
        set(&mut device, property, value);
    }
    device
}

/// Sets `property` of `device` from `value`; `false` when the property
/// is not one the bar reads.
pub(crate) fn set(device: &mut Device, property: &str, value: &OwnedValue) -> bool {
    match property {
        "Type" => device.kind = Kind::from_code(decode::unsigned(value).unwrap_or(0)),
        "IsPresent" => {
            if let Some(present) = decode::boolean(value) {
                device.present = present;
            }
        }
        "State" => {
            if let Some(state) = decode::unsigned(value) {
                device.state = State::from_code(state);
            }
        }
        "Percentage" => {
            if let Some(percent) = decode::number(value) {
                device.percent = percent.clamp(0.0, 100.0);
            }
        }
        "Energy" => {
            if let Some(energy) = decode::number(value) {
                device.energy = energy;
            }
        }
        "EnergyFull" => {
            if let Some(energy) = decode::number(value) {
                device.energy_full = energy;
            }
        }
        "EnergyRate" => {
            if let Some(rate) = decode::number(value) {
                device.energy_rate = rate;
            }
        }
        "TimeToEmpty" => device.time_to_empty = decode::seconds(value),
        "TimeToFull" => device.time_to_full = decode::seconds(value),
        "WarningLevel" => {
            if let Some(warning) = decode::unsigned(value) {
                device.warning = Warning::from_code(warning);
            }
        }
        "Capacity" => device.capacity = decode::number(value).filter(|capacity| *capacity > 0.0),
        "Online" => {
            if let Some(online) = decode::boolean(value) {
                device.online = online;
            }
        }
        "Model" => {
            if let Some(model) = decode::string(value) {
                device.model = model;
            }
        }
        "Vendor" => {
            if let Some(vendor) = decode::string(value) {
                device.vendor = vendor;
            }
        }
        _ => return false,
    }
    true
}

/// Sets the daemon's `property` of `power` from `value`; `false` when
/// the property is not one the bar reads.
pub(crate) fn set_daemon(power: &mut Power, property: &str, value: &OwnedValue) -> bool {
    match property {
        "OnBattery" => {
            if let Some(on_battery) = decode::boolean(value) {
                power.on_battery = on_battery;
            }
        }
        "LidIsPresent" => {
            if let Some(present) = decode::boolean(value) {
                power.lid_present = present;
            }
        }
        "LidIsClosed" => {
            if let Some(closed) = decode::boolean(value) {
                power.lid_closed = closed;
            }
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::Duration;

    use zbus::zvariant::Value;

    use super::*;

    fn props(entries: &[(&str, Value<'static>)]) -> HashMap<String, OwnedValue> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone().try_to_owned().unwrap()))
            .collect()
    }

    #[test]
    fn a_device_is_decoded_and_a_bad_value_keeps_the_last() {
        let battery = props(&[
            ("Type", Value::from(2_u32)),
            ("IsPresent", Value::from(true)),
            ("State", Value::from(2_u32)),
            ("Percentage", Value::from(140.5_f64)),
            ("TimeToEmpty", Value::from(5400_i64)),
            ("TimeToFull", Value::from(0_i64)),
            ("WarningLevel", Value::from(2_u32)),
            ("Capacity", Value::from(89.07_f64)),
            ("Vendor", Value::from("Sunwoda")),
            ("Model", Value::from("5B10W13926")),
        ]);
        let device = device("/org/freedesktop/UPower/devices/battery_BAT0", &battery);
        assert_eq!(device.kind, Kind::Battery);
        assert!(device.present);
        assert_eq!(device.state, State::Discharging);
        assert_eq!(device.percent, 100.0, "a percentage is clamped");
        assert_eq!(device.time_to_empty, Some(Duration::from_secs(5400)));
        assert_eq!(device.time_to_full, None);
        assert_eq!(device.warning, Warning::Discharging);
        assert_eq!(device.capacity, Some(89.07));
        assert_eq!(device.vendor, "Sunwoda");

        let mut device = device;
        assert!(!set(
            &mut device,
            "IconName",
            &Value::from("x").try_to_owned().unwrap()
        ));
        assert!(set(
            &mut device,
            "State",
            &Value::from("charged").try_to_owned().unwrap()
        ));
        assert_eq!(device.state, State::Discharging, "a string is no state");
        assert!(set(
            &mut device,
            "IsPresent",
            &Value::from(false).try_to_owned().unwrap()
        ));
        assert_eq!(device.charging(), None);
    }

    #[test]
    fn the_daemon_s_properties_are_set() {
        let mut power = Power::default();
        let daemon = props(&[
            ("OnBattery", Value::from(true)),
            ("LidIsPresent", Value::from(true)),
            ("DaemonVersion", Value::from("1.91.5")),
        ]);
        let mut known = 0;
        for (property, value) in &daemon {
            if set_daemon(&mut power, property, value) {
                known += 1;
            }
        }
        assert_eq!(known, 2);
        assert!(power.on_battery && power.lid_present && !power.lid_closed);
    }
}
