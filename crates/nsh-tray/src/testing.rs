//! A fake tray item, with a menu, on a private session bus (or the real
//! one), for apps' tests.
//!
//! The item follows the `StatusNotifierItem` specification as a bar reads
//! it: its properties, a menu (`DBusMenu`) with a submenu, and the
//! activations and menu events it records for a test to read back.
//!
//! ```no_run
//! let fake = nsh_tray::testing::FakeItem::start("fake");
//! // the app under test connects to `fake.address()`
//! fake.calls(); // what it was asked so far
//! ```

#![allow(missing_docs)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

type Calls = Arc<Mutex<Vec<String>>>;

/// A fake tray item on its own session bus.
pub struct FakeItem {
    address: String,
    well_known: String,
    daemon: Option<Child>,
    executor: Option<JoinHandle<()>>,
    stop: nsh_service::Sender<()>,
    connection: zbus::Connection,
    calls: Calls,
}

impl FakeItem {
    /// A private bus (`dbus-daemon --session`) with the item on it.
    pub fn start(name: &str) -> Self {
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--nopidfile", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon runs");
        let address = BufReader::new(daemon.stdout.take().expect("a stdout"))
            .lines()
            .next()
            .expect("dbus-daemon printed an address")
            .expect("dbus-daemon printed an address");
        assert!(
            address.starts_with("unix:"),
            "dbus-daemon printed {address}"
        );
        let mut fake = Self::open(Some(address), name);
        fake.daemon = Some(daemon);
        fake
    }

    /// The session bus of the desktop, for a hand-run demo.
    pub fn session(name: &str) -> Self {
        Self::open(None, name)
    }

    fn open(address: Option<String>, name: &str) -> Self {
        let calls: Calls = Arc::default();
        let well_known = format!("org.freedesktop.StatusNotifierItem-{name}");
        let connection = async_io::block_on(async {
            let builder = match &address {
                Some(address) => {
                    zbus::connection::Builder::address(zbus::Address::from_str(address)?)?
                }
                None => zbus::connection::Builder::session()?,
            };
            builder
                .name(well_known.as_str())?
                .serve_at(
                    "/StatusNotifierItem",
                    Item {
                        calls: calls.clone(),
                    },
                )?
                .serve_at(
                    "/MenuBar",
                    Menu {
                        calls: calls.clone(),
                    },
                )?
                .build()
                .await
        })
        .expect("the fake item connects");
        let (stop, mut stopped) = nsh_service::channel();
        let executor = std::thread::Builder::new()
            .name("nsh-tray-fake".to_owned())
            .spawn(move || {
                async_io::block_on(stopped.next());
            })
            .expect("the executor thread starts");
        // The host's watcher may come later than the item: keep asking.
        let registration = zbus::Connection::clone(&connection);
        let name = well_known.clone();
        std::thread::spawn(move || {
            for _ in 0..200 {
                let registered = async_io::block_on(async {
                    registration
                        .call_method(
                            Some("org.kde.StatusNotifierWatcher"),
                            "/StatusNotifierWatcher",
                            Some("org.kde.StatusNotifierWatcher"),
                            "RegisterStatusNotifierItem",
                            &(name.as_str(),),
                        )
                        .await
                        .is_ok()
                });
                if registered {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        Self {
            address: address.unwrap_or_default(),
            well_known,
            daemon: None,
            executor: Some(executor),
            stop,
            connection,
            calls,
        }
    }

    /// The bus's address, for the app under test.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// What the item was asked so far, in order.
    pub fn calls(&self) -> Vec<String> {
        self.calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Forgets what it was asked.
    pub fn forget_calls(&self) {
        self.calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
    }

    /// The item goes away: its name is released, the bus stays.
    pub fn quit(&self) {
        async_io::block_on(self.connection.release_name(self.well_known.as_str()))
            .expect("the name is released");
    }
}

struct Item {
    calls: Calls,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }
    #[zbus(property)]
    fn id(&self) -> &str {
        "fake"
    }
    #[zbus(property)]
    fn title(&self) -> &str {
        "Fake"
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }
    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }
    #[zbus(property)]
    fn icon_name(&self) -> &str {
        "application-x-executable"
    }
    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
        vec![(1, 1, [0xff, 0x10, 0x20, 0x30].to_vec())]
    }
    #[zbus(property)]
    fn attention_icon_name(&self) -> &str {
        ""
    }
    #[zbus(property)]
    fn attention_icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
        Vec::new()
    }
    #[zbus(property)]
    fn overlay_icon_name(&self) -> &str {
        ""
    }
    #[zbus(property)]
    fn overlay_icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
        Vec::new()
    }
    #[zbus(property)]
    #[allow(
        clippy::type_complexity,
        reason = "the specification's tooltip, as it is on the bus"
    )]
    fn tool_tip(&self) -> (&str, Vec<(i32, i32, Vec<u8>)>, &str, &str) {
        ("", Vec::new(), "Fake", "A fake item")
    }
    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'_> {
        ObjectPath::from_static_str("/MenuBar").expect("a path")
    }

    fn activate(&mut self, x: i32, y: i32) {
        self.record(format!("activate {x} {y}"));
    }
    fn secondary_activate(&mut self, x: i32, y: i32) {
        self.record(format!("secondary {x} {y}"));
    }
    fn scroll(&mut self, _delta: i32, _orientation: &str) {}

    #[zbus(signal)]
    async fn new_title(&self, _emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_icon(&self, _emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_attention_icon(&self, _emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_overlay_icon(&self, _emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_status(&self, _emitter: &SignalEmitter<'_>, status: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_tool_tip(&self, _emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

impl Item {
    fn record(&self, call: String) {
        self.calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(call);
    }
}

struct Menu {
    calls: Calls,
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    fn get_layout(
        &mut self,
        _parent_id: i32,
        _recursion_depth: i32,
        _property_names: Vec<String>,
    ) -> (u32, Layout) {
        let more = child(8, "More", vec![child(9, "Deep", Vec::new())]);
        (
            1,
            entry(
                0,
                "",
                vec![
                    child(6, "Open", Vec::new()),
                    child(7, "Line", Vec::new()),
                    more,
                ],
            ),
        )
    }

    fn get_property(&mut self, _id: i32, _name: &str) -> OwnedValue {
        Value::from("").try_to_owned().expect("a value")
    }

    fn event(&mut self, id: i32, event_id: &str, _data: Value<'_>, _timestamp: u32) {
        self.calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(format!("event {id} {event_id}"));
    }

    fn about_to_show(&mut self, id: i32) -> bool {
        self.calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(format!("about to show {id}"));
        false
    }

    fn about_to_show_group(&mut self, _ids: Vec<i32>) -> Vec<i32> {
        Vec::new()
    }

    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }
    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }
    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(signal)]
    async fn items_properties_updated(
        &self,
        _emitter: &SignalEmitter<'_>,
        updated: Vec<(i32, HashMap<String, OwnedValue>)>,
        removed: Vec<(i32, Vec<String>)>,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn layout_updated(
        &self,
        _emitter: &SignalEmitter<'_>,
        revision: u32,
        parent: i32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn item_activation_requested(
        &self,
        _emitter: &SignalEmitter<'_>,
        id: i32,
        timestamp: u32,
    ) -> zbus::Result<()>;
}

/// One line of a menu as `DBusMenu` lays it out: `(ia{sv}av)`.
/// A line of the layout, as `GetLayout` hands it over: an id, its
/// properties, and its children.
#[derive(zbus::zvariant::Value, zbus::zvariant::Type, serde::Serialize, serde::Deserialize)]
struct Layout {
    id: i32,
    fields: HashMap<String, OwnedValue>,
    submenus: Vec<OwnedValue>,
}

fn entry(id: i32, label: &str, children: Vec<OwnedValue>) -> Layout {
    let mut fields = HashMap::new();
    if !label.is_empty() {
        fields.insert(
            "label".to_owned(),
            Value::from(label.to_owned())
                .try_to_owned()
                .expect("a label"),
        );
    }
    if !children.is_empty() {
        fields.insert(
            "children-display".to_owned(),
            Value::from("submenu").try_to_owned().expect("a display"),
        );
    }
    Layout {
        id,
        fields,
        submenus: children,
    }
}

/// A line as its parent lists it: wrapped as a variant.
fn child(id: i32, label: &str, children: Vec<OwnedValue>) -> OwnedValue {
    let value: Value<'static> = entry(id, label, children).into();
    value.try_to_owned().expect("a line")
}

impl Drop for FakeItem {
    fn drop(&mut self) {
        self.stop.send(());
        let close = zbus::Connection::clone(&self.connection);
        let _ = async_io::block_on(close.close());
        if let Some(executor) = self.executor.take() {
            let _ = executor.join();
        }
        if let Some(mut daemon) = self.daemon.take() {
            let _ = daemon.kill();
            let _ = daemon.wait();
        }
    }
}
