//! UPower as nsh signals.

use std::rc::Rc;

use nsh_core::prelude::*;
use nsh_service::Deliver;

use crate::Error;
use crate::bus::{self, Update};
use crate::model::{Device, Power};

/// The signals, shared by the handle and the task that fills them.
#[derive(Clone)]
struct Ui {
    connected: Signal<bool>,
    power: Signal<Power>,
}

impl Ui {
    fn deliver(&self, update: Update) {
        match update {
            Update::Connected(power) => {
                self.power.set(power);
                self.connected.set(true);
            }
            Update::Power(power) => self.power.set(power),
            Update::Gone => {
                self.power.set(Power::default());
                self.connected.set(false);
            }
        }
    }
}

/// The machine's power as UPower reports it on the system bus, as
/// signals.
///
/// Call [`Upower::connect`] on the engine thread, under the owner that
/// keeps it (a component's body, an effect): the signals are that
/// thread's, and the listener ends with the owner. The bus is asked off
/// the engine thread: [`Upower::connected`] turns `true` when the
/// daemon has answered.
#[derive(Clone)]
pub struct Upower {
    inner: Rc<Inner>,
}

struct Inner {
    ui: Ui,
    /// Dropping it stops the listener.
    _task: Spawned<()>,
}

impl std::fmt::Debug for Upower {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Upower")
            .field("connected", &self.connected().get_untracked())
            .field("on_battery", &self.power().get_untracked().on_battery)
            .field("percent", &self.power().get_untracked().display.percent)
            .finish()
    }
}

impl Upower {
    /// Connects to the system bus.
    pub fn connect() -> Result<Self, Error> {
        Self::start(None)
    }

    /// Connects to the bus at `address` (a private one under test).
    pub fn to(address: &str) -> Result<Self, Error> {
        Self::start(Some(address.to_owned()))
    }

    fn start(address: Option<String>) -> Result<Self, Error> {
        let (sender, receiver) = nsh_service::channel();
        let stop = nsh_dbus::follow(
            "nsh-upower",
            address.clone(),
            |address, sender, stopped| Box::pin(bus::listen(address, sender, stopped)),
            Update::Gone,
            sender,
        )?;
        let ui = Ui {
            connected: signal(false),
            power: signal(Power::default()),
        };
        let apply_ui = ui.clone();
        let task = spawn(Deliver {
            receiver,
            apply: Rc::new(move |update| apply_ui.deliver(update)),
            stop,
        });
        Ok(Self {
            inner: Rc::new(Inner { ui, _task: task }),
        })
    }

    /// Whether the daemon answered.
    pub fn connected(&self) -> ReadSignal<bool> {
        self.inner.ui.connected.read_only()
    }

    /// The machine's power: the source, the lid, the device a bar shows.
    pub fn power(&self) -> ReadSignal<Power> {
        self.inner.ui.power.read_only()
    }

    /// The battery a bar shows: UPower's display device, when a battery
    /// is there.
    pub fn battery(&self) -> Memo<Option<Device>> {
        computed({
            let power = self.inner.ui.power;
            move || {
                let power = power.get();
                Some(power.display).filter(|display| display.present)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::OnceLock;
    use std::time::Duration;

    use nsh_testing::Headless;

    use super::*;
    use crate::testing::{FakeDaemon, State as Shown};

    static ADDRESS: OnceLock<String> = OnceLock::new();
    const WAIT: Duration = Duration::from_secs(10);

    /// Shows the bus, the source and the battery, as a bar reads them.
    #[component]
    fn Probe() -> impl IntoElement {
        let shown = signal(String::new());
        let upower = Upower::to(ADDRESS.get().unwrap()).unwrap();
        let connected = upower.connected();
        let battery = upower.battery();
        effect(move || {
            shown.set(format!(
                "{}|{}|{}|{:?}|{}",
                connected.get(),
                upower.power().get().on_battery,
                battery.with(|b| b.as_ref().map(|d| d.percent).unwrap_or_default()),
                battery.with(|b| b.as_ref().map(|d| d.state)),
                battery.with(|b| b
                    .as_ref()
                    .and_then(|d| d.time_left())
                    .map(|t| t.as_secs())
                    .unwrap_or_default()),
            ));
        });
        view().child(text(move || shown.get()))
    }

    #[test]
    fn the_engine_hears_the_battery_drain_and_charge() {
        let fake = FakeDaemon::start().unwrap();
        ADDRESS.set(fake.address.clone()).unwrap();
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            Probe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        app.wait_for_within("true|false|100|Some(FullyCharged)|0", WAIT)
            .unwrap();

        fake.set(Shown {
            on_battery: true,
            state: 2,
            percent: 54.0,
            time_to_empty: 5400,
            warning: 2,
            ..Default::default()
        });
        app.wait_for_within("true|true|54|Some(Discharging)|5400", WAIT)
            .unwrap();

        fake.set(Shown {
            on_battery: false,
            state: 1,
            percent: 54.0,
            time_to_empty: 0,
            time_to_full: 3600,
            warning: 1,
            ..Default::default()
        });
        app.wait_for_within("true|false|54|Some(Charging)|3600", WAIT)
            .unwrap();

        drop(app);
    }
}
