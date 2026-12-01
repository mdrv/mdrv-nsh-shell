//! A daemon that answers like UPower, on a private bus (a `dbus-daemon`
//! of its own; [`crate::Upower::to`] makes the module take it for the
//! system one): what it says is [`State`], and it tells the bus when
//! that changes.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::str::FromStr;
use std::sync::{Arc, Mutex};

use zbus::Connection;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use crate::model::{DAEMON, DEVICE, DISPLAY, NAME, PATH};

type Error = Box<dyn std::error::Error + Send + Sync>;

/// One `PropertiesChanged` to send: the object, its interface, the new
/// values.
type Told<'a> = (&'a str, &'a str, Vec<(&'a str, Value<'a>)>);

/// What the machine does, as the fake reports it: its source, and the
/// battery (the display device and `battery_BAT0` say the same).
#[derive(Debug, Clone, PartialEq)]
pub struct State {
    /// Whether the machine runs on the battery.
    pub on_battery: bool,
    /// Whether the lid is closed.
    pub lid_closed: bool,
    /// Whether the battery is there.
    pub present: bool,
    /// The charging state, as UPower numbers it (1 charging, 2
    /// discharging, 3 fully charged).
    pub state: u32,
    /// How full, in percent.
    pub percent: f64,
    /// How long until empty, in seconds (0 for none).
    pub time_to_empty: i64,
    /// How long until full, in seconds (0 for none).
    pub time_to_full: i64,
    /// The warning level, as UPower numbers it (1 none, 2 discharging,
    /// 3 low, 4 critical).
    pub warning: u32,
    /// How fast it fills or drains, in watts.
    pub energy_rate: f64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            on_battery: false,
            lid_closed: false,
            present: true,
            state: 3,
            percent: 100.0,
            time_to_empty: 0,
            time_to_full: 0,
            warning: 1,
            energy_rate: 0.0,
        }
    }
}

/// The daemon on its bus. Dropping it ends the bus.
pub struct FakeDaemon {
    /// The bus's address, for [`crate::Upower::to`].
    pub address: String,
    daemon: Option<Child>,
    executor: Option<std::thread::JoinHandle<()>>,
    stop: nsh_service::Sender<()>,
    connection: Connection,
    state: Arc<Mutex<State>>,
}

impl FakeDaemon {
    /// Starts the bus and the daemon on it.
    pub fn start() -> Result<Self, Error> {
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--nopidfile", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()?;
        let address = BufReader::new(daemon.stdout.take().unwrap())
            .lines()
            .next()
            .ok_or("dbus-daemon printed no address")??;
        if !address.starts_with("unix:") {
            let _ = daemon.kill();
            return Err(format!("dbus-daemon's address is odd: {address}").into());
        }

        // The connection's tasks need a thread that drives them: this
        // one waits for nothing until the daemon is dropped.
        let (stop, mut stopped) = nsh_service::channel();
        let executor = std::thread::Builder::new()
            .name("nsh-upower-fake".into())
            .spawn(move || {
                async_io::block_on(stopped.next());
            })?;

        let state = Arc::new(Mutex::new(State::default()));
        let connection = async_io::block_on(async {
            let connection =
                zbus::connection::Builder::address(zbus::Address::from_str(&address)?)?
                    .build()
                    .await?;
            connection
                .object_server()
                .at(
                    PATH,
                    Daemon {
                        state: state.clone(),
                    },
                )
                .await?;
            connection
                .object_server()
                .at(
                    DISPLAY,
                    Battery {
                        state: state.clone(),
                    },
                )
                .await?;
            connection
                .object_server()
                .at(
                    "/org/freedesktop/UPower/devices/battery_BAT0",
                    Battery {
                        state: state.clone(),
                    },
                )
                .await?;
            connection
                .object_server()
                .at(
                    "/org/freedesktop/UPower/devices/line_power_AC",
                    LinePower {
                        state: state.clone(),
                    },
                )
                .await?;
            connection.request_name(NAME).await?;
            Ok::<_, zbus::Error>(connection)
        })?;

        Ok(Self {
            address,
            daemon: Some(daemon),
            executor: Some(executor),
            stop,
            connection,
            state,
        })
    }

    /// The bus's address, for [`crate::Upower::to`].
    pub fn address(&self) -> &str {
        &self.address
    }

    /// What it reports now.
    pub fn state(&self) -> State {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Reports `state`, telling the bus of what changed, as the daemon
    /// does.
    pub fn set(&self, state: State) {
        let mut told = Vec::new();
        let (mut daemon, mut display) = (Vec::new(), Vec::new());
        {
            let mut now = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if now.on_battery != state.on_battery {
                daemon.push(("OnBattery", Value::from(state.on_battery)));
            }
            if now.lid_closed != state.lid_closed {
                daemon.push(("LidIsClosed", Value::from(state.lid_closed)));
            }
            if now.present != state.present {
                display.push(("IsPresent", Value::from(state.present)));
            }
            if now.state != state.state {
                display.push(("State", Value::from(state.state)));
            }
            if now.percent != state.percent {
                display.push(("Percentage", Value::from(state.percent)));
            }
            if now.time_to_empty != state.time_to_empty {
                display.push(("TimeToEmpty", Value::from(state.time_to_empty)));
            }
            if now.time_to_full != state.time_to_full {
                display.push(("TimeToFull", Value::from(state.time_to_full)));
            }
            if now.warning != state.warning {
                display.push(("WarningLevel", Value::from(state.warning)));
            }
            if now.energy_rate != state.energy_rate {
                display.push(("EnergyRate", Value::from(state.energy_rate)));
            }
            *now = state;
        }
        for (path, interface, changed) in
            [(PATH, DAEMON, &mut daemon), (DISPLAY, DEVICE, &mut display)]
        {
            if !changed.is_empty() {
                told.push((path, interface, std::mem::take(changed)));
            }
        }
        self.emit(told);
    }

    fn emit(&self, told: Vec<Told<'_>>) {
        for (path, interface, changed) in told {
            let changed: HashMap<String, OwnedValue> = changed
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value.try_to_owned().unwrap()))
                .collect();
            let _ = async_io::block_on(self.connection.emit_signal(
                None::<&str>,
                path,
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                &(interface.to_owned(), changed, Vec::<String>::new()),
            ));
        }
    }
}

impl Drop for FakeDaemon {
    fn drop(&mut self) {
        self.stop.send(());
        let connection = self.connection.clone();
        let _ = async_io::block_on(connection.close());
        if let Some(executor) = self.executor.take() {
            let _ = executor.join();
        }
        if let Some(mut daemon) = self.daemon.take() {
            let _ = daemon.kill();
            let _ = daemon.wait();
        }
    }
}

/// The daemon: the machine's power, and the devices' list.
struct Daemon {
    state: Arc<Mutex<State>>,
}

#[zbus::interface(name = "org.freedesktop.UPower")]
impl Daemon {
    #[zbus(property)]
    fn on_battery(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_battery
    }

    #[zbus(property)]
    fn lid_is_present(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn lid_is_closed(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .lid_closed
    }

    #[zbus(property)]
    fn daemon_version(&self) -> &str {
        "0.99-fake"
    }

    fn get_display_device(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(DISPLAY).unwrap()
    }

    fn enumerate_devices(&self) -> Vec<OwnedObjectPath> {
        [
            DISPLAY,
            "/org/freedesktop/UPower/devices/battery_BAT0",
            "/org/freedesktop/UPower/devices/line_power_AC",
        ]
        .into_iter()
        .map(|path| OwnedObjectPath::try_from(path).unwrap())
        .collect()
    }

    fn get_critical_action(&self) -> &str {
        "Suspend"
    }
}

/// The battery: the display device and `battery_BAT0`.
struct Battery {
    state: Arc<Mutex<State>>,
}

#[zbus::interface(name = "org.freedesktop.UPower.Device")]
impl Battery {
    #[zbus(property)]
    fn type_(&self) -> u32 {
        2
    }

    #[zbus(property)]
    fn is_present(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).present
    }

    #[zbus(property)]
    fn state(&self) -> u32 {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).state
    }

    #[zbus(property)]
    fn percentage(&self) -> f64 {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).percent
    }

    #[zbus(property)]
    fn energy(&self) -> f64 {
        30.0
    }

    #[zbus(property)]
    fn energy_full(&self) -> f64 {
        42.77
    }

    #[zbus(property)]
    fn energy_rate(&self) -> f64 {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .energy_rate
    }

    #[zbus(property)]
    fn time_to_empty(&self) -> i64 {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .time_to_empty
    }

    #[zbus(property)]
    fn time_to_full(&self) -> i64 {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .time_to_full
    }

    #[zbus(property)]
    fn warning_level(&self) -> u32 {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).warning
    }

    #[zbus(property)]
    fn capacity(&self) -> f64 {
        89.07
    }

    #[zbus(property)]
    fn power_supply(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn model(&self) -> &str {
        "5B10W13926"
    }

    #[zbus(property)]
    fn vendor(&self) -> &str {
        "Sunwoda"
    }
}

/// The charger.
struct LinePower {
    state: Arc<Mutex<State>>,
}

#[zbus::interface(name = "org.freedesktop.UPower.Device")]
impl LinePower {
    #[zbus(property)]
    fn type_(&self) -> u32 {
        1
    }

    #[zbus(property)]
    fn online(&self) -> bool {
        !self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_battery
    }

    #[zbus(property)]
    fn power_supply(&self) -> bool {
        true
    }
}
