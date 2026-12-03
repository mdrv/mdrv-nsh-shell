//! What the D-Bus service modules share: a connection to a bus, the
//! reading of property values (which are lenient: a daemon's idea of a
//! type is not law), and the `PropertiesChanged` signals they follow.
//!
//! A service module ([`nsh_mpris`], [`nsh_upower`]) keeps its own
//! listener thread, running one async task under `async_io::block_on`;
//! this crate is what those tasks start from.

use std::collections::HashMap;
use std::str::FromStr;
use std::time::Duration;

use zbus::Message;
use zbus::zvariant::{OwnedValue, Value};

mod error;
mod follow;

pub use self::changed::{Changed, properties_changed};
pub use self::connect::{Bus, connect, connect_blocking};
pub use self::error::Error;
pub use self::follow::{Listen, follow};

/// The machine's power, asked of logind.
pub mod logind;

/// The reading of property values.
pub mod decode {
    use super::*;

    /// A boolean.
    pub fn boolean(value: &Value<'_>) -> Option<bool> {
        match value {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// Any integer or float, as the number a bar computes with.
    pub fn number(value: &Value<'_>) -> Option<f64> {
        match value {
            Value::U8(v) => Some(f64::from(*v)),
            Value::U16(v) => Some(f64::from(*v)),
            Value::U32(v) => Some(f64::from(*v)),
            Value::U64(v) => Some(*v as f64),
            Value::I16(v) => Some(f64::from(*v)),
            Value::I32(v) => Some(f64::from(*v)),
            Value::I64(v) => Some(*v as f64),
            Value::F64(v) => Some(*v),
            _ => None,
        }
    }

    /// An unsigned integer, as the number a bar shows.
    pub fn unsigned(value: &Value<'_>) -> Option<u32> {
        number(value)
            .filter(|v| *v >= 0.0 && *v <= f64::from(u32::MAX))
            .map(|v| v as u32)
    }

    /// A string (an object path reads as one too).
    pub fn string(value: &Value<'_>) -> Option<String> {
        match value {
            Value::Str(s) => Some(s.as_str().to_owned()),
            Value::ObjectPath(p) => Some(p.as_str().to_owned()),
            _ => None,
        }
    }

    /// Strings: an array of them, or one on its own (some daemons send
    /// one string where the spec says an array).
    pub fn strings(value: &Value<'_>) -> Vec<String> {
        match value {
            Value::Array(items) => items.iter().filter_map(string).collect(),
            Value::Str(s) => vec![s.as_str().to_owned()],
            _ => Vec::new(),
        }
    }

    /// A number of microseconds, as a duration (a negative one is
    /// "none").
    pub fn micros(value: &Value<'_>) -> Option<Duration> {
        number(value)
            .filter(|v| *v >= 0.0)
            .map(|v| Duration::from_micros(v as u64))
    }

    /// A number of seconds, as a duration (zero or less is "none").
    pub fn seconds(value: &Value<'_>) -> Option<Duration> {
        number(value)
            .filter(|v| *v > 0.0)
            .map(Duration::from_secs_f64)
    }
}

mod changed {
    use super::*;

    /// What one `PropertiesChanged` signal says.
    #[derive(Debug, Clone, PartialEq)]
    pub struct Changed {
        /// The object the properties are of.
        pub path: String,
        /// The interface they are of.
        pub interface: String,
        /// The new values.
        pub changed: Vec<(String, OwnedValue)>,
        /// The properties whose values went unknown and are to be read again.
        pub invalidated: Vec<String>,
    }

    /// Reads a `PropertiesChanged` signal, if `message` is a well-formed one.
    pub fn properties_changed(message: &Message) -> Option<Changed> {
        if message.message_type() != zbus::message::Type::Signal
            || message.header().member()?.as_str() != "PropertiesChanged"
        {
            return None;
        }
        let header = message.header();
        let path = header.path()?.as_str().to_owned();
        let Ok((interface, changed, invalidated)) =
            message
                .body()
                .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
        else {
            return None;
        };
        Some(Changed {
            path,
            interface,
            changed: changed.into_iter().collect(),
            invalidated,
        })
    }
}

mod connect {
    use super::*;

    /// Which bus a service is on.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Bus {
        /// The user's session: media players, the tray, portals.
        Session,
        /// The machine's: power, the disks, the login manager.
        System,
    }

    /// A connection to `bus`, or to the bus at `address` (a test's).
    pub async fn connect(address: Option<&str>, bus: Bus) -> zbus::Result<zbus::Connection> {
        let builder = match address {
            Some(address) => zbus::connection::Builder::address(zbus::Address::from_str(address)?),
            None => match bus {
                Bus::Session => zbus::connection::Builder::session(),
                Bus::System => zbus::connection::Builder::system(),
            },
        };
        builder?.build().await
    }

    /// The same, for a thread that may block (a call from a press).
    pub fn connect_blocking(
        address: Option<&str>,
        bus: Bus,
    ) -> zbus::Result<zbus::blocking::Connection> {
        let builder = match address {
            Some(address) => {
                zbus::blocking::connection::Builder::address(zbus::Address::from_str(address)?)
            }
            None => match bus {
                Bus::Session => zbus::blocking::connection::Builder::session(),
                Bus::System => zbus::blocking::connection::Builder::system(),
            },
        };
        builder?.build()
    }
}

/// Everything `destination` says of `interface` at `path`, without a
/// proxy cache (the caller keeps its own state).
pub async fn all(
    conn: &zbus::Connection,
    destination: &str,
    path: &str,
    interface: &str,
) -> zbus::Result<HashMap<String, OwnedValue>> {
    let props = zbus::fdo::PropertiesProxy::builder(conn)
        .destination(destination)?
        .path(path)?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await?;
    props
        .get_all(interface.try_into().unwrap())
        .await
        .map_err(Into::into)
}

/// Calls `method` on `destination`'s `path`'s `interface` with `body`,
/// on a connection of its own: the caller runs off the engine thread
/// (`blocking`), and a connection costs a handshake, which a bar can
/// pay per press but not per frame. An error reply comes back as a
/// `Message` for the caller to read.
pub fn call<B: zbus::zvariant::DynamicType + zbus::export::serde::Serialize + std::fmt::Debug>(
    address: Option<&str>,
    bus: Bus,
    destination: &str,
    path: &str,
    interface: &str,
    method: &str,
    body: &B,
) -> zbus::Result<Message> {
    let conn = connect_blocking(address, bus)?;
    let proxy = zbus::blocking::Proxy::new(&conn, destination, path, interface)?;
    proxy.call_method(method, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_signal_reads_or_is_not_one() {
        let signal = Message::signal(
            "/org/freedesktop/UPower/devices/DisplayDevice",
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
        )
        .unwrap()
        .build(&(
            "org.freedesktop.UPower.Device",
            HashMap::from([("Percentage", Value::from(50.0_f64))]),
            vec!["TimeToFull"],
        ))
        .unwrap();
        let changed = properties_changed(&signal).unwrap();
        assert_eq!(
            changed.path,
            "/org/freedesktop/UPower/devices/DisplayDevice"
        );
        assert_eq!(changed.interface, "org.freedesktop.UPower.Device");
        assert_eq!(changed.changed.len(), 1);
        assert_eq!(changed.invalidated, ["TimeToFull"]);
        let call = Message::method_call("/org/freedesktop/UPower", "GetDisplayDevice")
            .unwrap()
            .destination("org.freedesktop.UPower")
            .unwrap()
            .interface("org.freedesktop.UPower")
            .unwrap()
            .build(&())
            .unwrap();
        assert!(properties_changed(&call).is_none());
        let other = Message::signal(
            "/org/freedesktop/UPower",
            "org.freedesktop.UPower",
            "DeviceAdded",
        )
        .unwrap()
        .build(&(String::from("/org/freedesktop/UPower/devices/battery_BAT0"),))
        .unwrap();
        assert!(properties_changed(&other).is_none());
    }

    #[test]
    fn a_value_reads_as_what_it_is_or_as_nothing() {
        assert_eq!(decode::boolean(&Value::from(true)), Some(true));
        assert_eq!(decode::boolean(&Value::from(1_u32)), None);
        assert_eq!(decode::number(&Value::from(-7_i32)), Some(-7.0));
        assert_eq!(decode::unsigned(&Value::from(2.5_f64)), Some(2));
        assert_eq!(decode::unsigned(&Value::from(-1_i32)), None);
        assert_eq!(decode::strings(&Value::from("one")), ["one"]);
        assert_eq!(decode::strings(&Value::from(vec!["a", "b"])), ["a", "b"]);
        assert_eq!(
            decode::micros(&Value::from(1_500_000_i64)),
            Some(Duration::from_millis(1500))
        );
        assert_eq!(decode::micros(&Value::from(-1_i64)), None);
        assert_eq!(
            decode::seconds(&Value::from(90_u32)),
            Some(Duration::from_secs(90))
        );
        assert_eq!(decode::seconds(&Value::from(0_u32)), None);
    }
}
