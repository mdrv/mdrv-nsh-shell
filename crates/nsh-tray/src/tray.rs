//! The tray on the engine thread.
//!
//! `Tray::connect` starts a thread of its own (`nsh-tray`) where the
//! `system-tray` client listens on the session bus under a small tokio
//! runtime (the client spawns its own tasks). The thread turns what it
//! hears into the tray's items, a list an app reads as a signal, and takes
//! the app's commands back through a queue: activations, and the events of
//! the items' menus.
//!
//! The thread also becomes a watcher (`org.kde.StatusNotifierWatcher`) when
//! no other host is one, and otherwise registers as a host with the one
//! there is, so it lives beside another tray while that one runs.

use std::rc::Rc;
use std::time::{Duration, Instant};

use nsh_core::prelude::*;
use nsh_service::Deliver;
use nsh_service::{Backoff, Sender, Stop, channel};
use system_tray::client::{ActivateRequest, Client, Event};
use system_tray::item::StatusNotifierItem;
use system_tray::menu::TrayMenu;
use tokio::sync::mpsc;

use crate::error::Error;
use crate::model::TrayItem;

/// The side of an item's icon, in pixels, as a bar shows it.
const ICON_SIZE: u32 = 24;
/// How long to wait before the thread comes back after the bus failed.
const BACKOFF_START: Duration = Duration::from_millis(200);
const BACKOFF_MAX: Duration = Duration::from_secs(2);
/// How often the thread looks at its stop flag.
const TICK: Duration = Duration::from_millis(250);

/// What the tray holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    /// Its items, in the order they came.
    Items(Vec<TrayItem>),
    /// The bus went away: nothing is held until it comes back.
    Gone,
}

/// What an app asks of an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Its activation (a press): where, on the screen.
    Activate {
        /// The item's address.
        address: String,
        /// The press's x.
        x: i32,
        /// The press's y.
        y: i32,
    },
    /// Its secondary activation (a press with the other button).
    Secondary {
        /// The item's address.
        address: String,
        /// The press's x.
        x: i32,
        /// The press's y.
        y: i32,
    },
    /// A line of its menu was chosen.
    MenuEvent {
        /// The item's address.
        address: String,
        /// Its menu's path.
        menu_path: String,
        /// The line's id.
        id: i32,
    },
    /// A menu is about to open: the item may bring its lines up to date.
    AboutToShow {
        /// The item's address.
        address: String,
        /// Its menu's path.
        menu_path: String,
        /// The line about to show (`0` for the root).
        id: i32,
    },
}

#[derive(Clone)]
struct Ui {
    items: Signal<Vec<TrayItem>>,
}

impl Ui {
    fn deliver(&self, update: Update) {
        match update {
            Update::Items(items) => self.items.set(items),
            Update::Gone => self.items.set(Vec::new()),
        }
    }
}

/// The tray's items as signals, and what an app asks of them.
///
/// Clones share one thread; the last clone's end stops it.
pub struct Tray {
    inner: Rc<Inner>,
}

struct Inner {
    ui: Ui,
    commands: mpsc::UnboundedSender<Command>,
    /// Dropping it stops the thread.
    _task: Spawned<()>,
}

impl Clone for Tray {
    fn clone(&self) -> Self {
        Self {
            inner: Rc::clone(&self.inner),
        }
    }
}

impl std::fmt::Debug for Tray {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tray")
            .field("items", &self.inner.ui.items.get_untracked().len())
            .finish()
    }
}

impl Tray {
    /// Connects to the session bus and starts listening.
    pub fn connect() -> Result<Self, Error> {
        let (sender, receiver) = channel();
        let (commands, inbox) = mpsc::unbounded_channel();
        let stop = Stop::spawn("nsh-tray", move |stop| run(sender, inbox, stop))?;
        let ui = Ui {
            items: signal(Vec::new()),
        };
        let apply = ui.clone();
        let task = spawn(Deliver {
            receiver,
            apply: Rc::new(move |update| apply.deliver(update)),
            stop,
        });
        Ok(Self {
            inner: Rc::new(Inner {
                ui,
                commands,
                _task: task,
            }),
        })
    }

    /// The items, in the order they came; empty without a bus.
    pub fn items(&self) -> ReadSignal<Vec<TrayItem>> {
        self.inner.ui.items.read_only()
    }

    /// The item at an address, as it was last heard.
    pub fn get(&self, address: &str) -> Option<TrayItem> {
        self.inner
            .ui
            .items
            .get_untracked()
            .into_iter()
            .find(|item| item.address == address)
    }

    /// Asks an item for its activation at a point of the screen.
    pub fn activate(&self, address: &str, x: i32, y: i32) {
        self.send(Command::Activate {
            address: address.to_owned(),
            x,
            y,
        });
    }

    /// Asks an item for its secondary activation at a point of the screen.
    pub fn secondary(&self, address: &str, x: i32, y: i32) {
        self.send(Command::Secondary {
            address: address.to_owned(),
            x,
            y,
        });
    }

    /// Tells an item a line of its menu was chosen.
    pub fn menu_event(&self, address: &str, menu_path: &str, id: i32) {
        self.send(Command::MenuEvent {
            address: address.to_owned(),
            menu_path: menu_path.to_owned(),
            id,
        });
    }

    /// Tells an item a line of its menu is about to show (`0` for the
    /// root), so it may bring its lines up to date before they are read.
    pub fn about_to_show(&self, address: &str, menu_path: &str, id: i32) {
        self.send(Command::AboutToShow {
            address: address.to_owned(),
            menu_path: menu_path.to_owned(),
            id,
        });
    }

    fn send(&self, command: Command) {
        if let Err(error) = self.inner.commands.send(command) {
            log::warn!("tray: {error}; its thread is gone");
        }
    }
}

fn run(sender: Sender<Update>, mut inbox: mpsc::UnboundedReceiver<Command>, stop: Stop) {
    let mut backoff = Backoff::new(BACKOFF_START, BACKOFF_MAX);
    while !stop.stopped() {
        let held = Instant::now();
        match listen(&sender, &mut inbox, &stop) {
            Ok(()) => break,
            Err(error) => log::warn!("tray: {error}; coming back"),
        }
        sender.send(Update::Gone);
        if held.elapsed() >= Duration::from_secs(1) {
            backoff.reset();
        }
        if stop.sleep(backoff.wait()) {
            break;
        }
    }
    sender.close();
}

fn listen(
    sender: &Sender<Update>,
    inbox: &mut mpsc::UnboundedReceiver<Command>,
    stop: &Stop,
) -> Result<(), Error> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async move {
        let client = Client::new().await?;
        let mut events = client.subscribe();
        let mut order = Vec::new();
        sender.send(Update::Items(snapshot(&client, &mut order)));
        let mut tick = tokio::time::interval(TICK);
        loop {
            tokio::select! {
                event = events.recv() => match event {
                    Ok(Event::Remove(address)) => {
                        order.retain(|known: &String| *known != address);
                        sender.send(Update::Items(snapshot(&client, &mut order)));
                    }
                    Ok(_) => sender.send(Update::Items(snapshot(&client, &mut order))),
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        sender.send(Update::Items(snapshot(&client, &mut order)));
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return Err(Error::BusEnded),
                },
                command = inbox.recv() => {
                    let Some(command) = command else { return Ok(()) };
                    if let Err(error) = command.run(&client).await {
                        log::warn!("tray: {error}");
                    }
                }
                _ = tick.tick() => {
                    if stop.stopped() {
                        return Ok(());
                    }
                }
            }
        }
    })
}

/// The items from the client's state, in the order they came; ones the
/// state has and the order lost (after a lag) follow, sorted.
fn snapshot(client: &Client, order: &mut Vec<String>) -> Vec<TrayItem> {
    let state = client.items();
    let state = state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut items = Vec::with_capacity(state.len());
    order.retain(|address| match state.get(address) {
        Some((item, menu)) => {
            items.push(from_state(address, item, menu.as_ref()));
            true
        }
        None => false,
    });
    let mut lost: Vec<_> = state
        .keys()
        .filter(|address| !order.contains(address))
        .cloned()
        .collect();
    lost.sort();
    for address in lost {
        if let Some((item, menu)) = state.get(&address) {
            items.push(from_state(&address, item, menu.as_ref()));
        }
        order.push(address);
    }
    items
}

fn from_state(address: &str, item: &StatusNotifierItem, menu: Option<&TrayMenu>) -> TrayItem {
    TrayItem::new(address, item, item.menu.as_deref(), menu, ICON_SIZE)
}

impl Command {
    async fn run(&self, client: &Client) -> Result<(), Error> {
        let request = match self {
            Self::Activate { address, x, y } => ActivateRequest::Default {
                address: address.clone(),
                x: *x,
                y: *y,
            },
            Self::Secondary { address, x, y } => ActivateRequest::Secondary {
                address: address.clone(),
                x: *x,
                y: *y,
            },
            Self::MenuEvent {
                address,
                menu_path,
                id,
            } => ActivateRequest::MenuItem {
                address: address.clone(),
                menu_path: menu_path.clone(),
                submenu_id: *id,
            },
            Self::AboutToShow {
                address,
                menu_path,
                id,
            } => {
                client
                    .about_to_show_menuitem(address.clone(), menu_path.clone(), *id)
                    .await?;
                return Ok(());
            }
        };
        client.activate(request).await?;
        Ok(())
    }
}

#[cfg(test)]
#[allow(unsafe_code)]
mod tests {
    use std::time::Duration;

    use nsh_testing::Headless;

    use super::*;

    const WAIT: Duration = Duration::from_secs(10);
    const FAKE: &str = "org.freedesktop.StatusNotifierItem-fake";

    #[component]
    fn Probe() -> impl IntoElement {
        let tray = Tray::connect().unwrap();
        let shown = tray.clone();
        let names = computed(move || {
            shown
                .items()
                .get()
                .into_iter()
                .map(|item| {
                    format!(
                        "{}#{:?}",
                        item.id,
                        item.menu.as_ref().map(|(_, menu)| menu.entries.len())
                    )
                })
                .collect::<Vec<_>>()
        });
        let pressed = tray.clone();
        let lined = tray.clone();
        view()
            .flex()
            .flex_col()
            .child(text(move || format!("{}!", names.get().join(" "))))
            .child(view().child(text("Press")).on_press(move || {
                pressed.activate(FAKE, 3, 4);
            }))
            .child(view().child(text("Line")).on_press(move || {
                lined.about_to_show(FAKE, "/MenuBar", 0);
                lined.menu_event(FAKE, "/MenuBar", 7);
            }))
    }

    #[test]
    fn the_engine_hears_an_item_come_be_pressed_and_go() {
        let _ = tracing_subscriber::fmt()
            .with_env_filter("warn,system_tray=debug,nsh_tray=debug")
            .with_test_writer()
            .try_init();
        let fake = crate::testing::FakeItem::start("fake");
        // The client finds the session bus by this variable alone; this
        // test binary's other tests never read it.
        unsafe { std::env::set_var("DBUS_SESSION_BUS_ADDRESS", fake.address()) };
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            Probe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        app.wait_for_within("fake#Some(3)!", WAIT).unwrap();
        app.press("Press").unwrap();
        wait_until("the activation", || fake.calls() == ["activate 3 4"]);
        app.press("Line").unwrap();
        wait_until("the menu event", || {
            fake.calls() == ["activate 3 4", "about to show 0", "event 7 clicked"]
        });
        fake.quit();
        app.wait_for_within("!", WAIT).unwrap();
        drop(app);
        drop(fake);
    }

    fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(
                started.elapsed() < WAIT,
                "{what} never happened in {WAIT:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
