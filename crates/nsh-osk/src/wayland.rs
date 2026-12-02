//! The virtual keyboard over Wayland: a device of its own, with the keyboard's keymap.
//!
//! The keyboard is a client of the compositor on a connection of its own. It creates one
//! virtual keyboard, hands over the keymap once, and then only sends: the protocol has no
//! events. So the thread that owns the connection sends what the keyboard's hand makes
//! of each touch, and asks the compositor for a roundtrip now and then, which is how a
//! refused request or a lost compositor shows.

use std::io::Write;
use std::os::unix::io::AsFd;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use std::sync::Arc;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_registry::{Event, WlRegistry},
        wl_seat::WlSeat,
    },
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::{Event as Manager, ZwpVirtualKeyboardManagerV1},
    zwp_virtual_keyboard_v1::{Event as Keyboard, ZwpVirtualKeyboardV1},
};

use crate::error::Error;
use crate::input::Event as KeyboardEvent;
use crate::keymap::Keymap;
use nsh_service::{Backoff, Sender, Stop};

use crate::osk::Update;

/// The thread's waits between looks at the stop flag.
const TICK: Duration = Duration::from_millis(250);

/// How long the thread waits before it comes back after a loss, and at most.
const BACKOFF_START: Duration = Duration::from_millis(200);
const BACKOFF_MAX: Duration = Duration::from_secs(2);

/// The keyboard on the compositor's side.
struct Virtual {
    connection: Connection,
    queue: EventQueue<Client>,
    client: Client,
    keyboard: ZwpVirtualKeyboardV1,
    /// The keymap the compositor read last, grown when keys are added.
    keymap: Arc<Keymap>,
    /// The masks the keyboard's latches hold now, as `modifiers` takes them.
    masks: u32,
}

impl Virtual {
    /// Connect to the compositor and create the keyboard, with the keymap.
    fn connect(keymap: Arc<Keymap>) -> Result<Self, Error> {
        if std::env::var_os("WAYLAND_DISPLAY").is_none() {
            return Err(Error::NoDisplay);
        }
        let connection =
            Connection::connect_to_env().map_err(|error| Error::Wayland(error.to_string()))?;
        let (globals, mut queue) = registry_queue_init::<Client>(&connection)
            .map_err(|error| Error::Wayland(error.to_string()))?;
        let mut client = Client;
        queue
            .roundtrip(&mut client)
            .map_err(|error| Error::Wayland(error.to_string()))?;
        let name = ZwpVirtualKeyboardManagerV1::interface().name;
        let offered = globals
            .contents()
            .with_list(|list| list.iter().any(|global| global.interface == name));
        if !offered {
            return Err(Error::NoProtocol);
        }
        let handle = queue.handle();
        let refused = |error: wayland_client::globals::BindError| Error::Wayland(error.to_string());
        let manager = globals
            .bind::<ZwpVirtualKeyboardManagerV1, _, _>(&handle, 1..=1, ())
            .map_err(refused)?;
        // The keyboard belongs to the seat, as every keyboard does; nothing else is asked
        // of the seat.
        let seat = globals
            .bind::<WlSeat, _, _>(&handle, 1..=1, ())
            .map_err(refused)?;
        let keyboard = manager.create_virtual_keyboard(&seat, &handle, ());
        let mut device = Self {
            connection,
            queue,
            client,
            keyboard,
            keymap: Arc::clone(&keymap),
            masks: 0,
        };
        device.send_keymap(&keymap)?;
        device.roundtrip()?;
        Ok(device)
    }

    /// The keymap, in a file the compositor maps.
    fn send_keymap(&self, keymap: &Keymap) -> Result<(), Error> {
        let text = keymap.text();
        // The request duplicates the descriptor, so the file lives and dies here.
        let file = memfd::MemfdOptions::default()
            .create("nsh-osk-keymap")
            .map_err(|error| Error::Wayland(format!("no keymap file: {error}")))?;
        file.as_file()
            .write_all(text.as_bytes())
            .map_err(|error| Error::Wayland(format!("the keymap file: {error}")))?;
        self.keyboard
            .keymap(1, file.as_file().as_fd(), text.len() as u32);
        Ok(())
    }

    /// Send the events of a touch, then hear the compositor out.
    fn apply(&mut self, events: &[KeyboardEvent]) -> Result<(), Error> {
        for event in events {
            match event {
                // The protocol's keycodes are evdev's, eight below the
                // keymap's (xkb numbers its keys from eight); a client adds
                // the eight back over the keymap this thread handed it.
                KeyboardEvent::Key { code, down } => {
                    self.keyboard.key(now_ms(), code - 8, u32::from(*down))
                }
                KeyboardEvent::Mod(m, on) => {
                    let mask = self.keymap.mask(*m);
                    self.masks = if *on {
                        self.masks | mask
                    } else {
                        self.masks & !mask
                    };
                    self.keyboard.modifiers(self.masks, 0, 0, 0)
                }
                KeyboardEvent::Keymap(keymap) => {
                    self.keymap = Arc::clone(keymap);
                    self.send_keymap(keymap)?;
                }
            }
        }
        self.roundtrip()
    }

    /// Ask the compositor for a roundtrip: a lost compositor or a refused request
    /// shows here.
    fn roundtrip(&mut self) -> Result<(), Error> {
        self.queue
            .roundtrip(&mut self.client)
            .map(|_| ())
            .map_err(|error| Error::Wayland(error.to_string()))
    }
}

impl Drop for Virtual {
    fn drop(&mut self) {
        self.keyboard.destroy();
        let _ = self.connection.flush();
    }
}

/// The keyboard's state on the connection: nothing to keep.
struct Client;

impl Dispatch<WlRegistry, GlobalListContents> for Client {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpVirtualKeyboardManagerV1, ()> for Client {
    fn event(
        _: &mut Self,
        _: &ZwpVirtualKeyboardManagerV1,
        _: Manager,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for Client {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: wayland_client::protocol::wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpVirtualKeyboardV1, ()> for Client {
    fn event(
        _: &mut Self,
        _: &ZwpVirtualKeyboardV1,
        _: Keyboard,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// The keyboard's thread: keep a keyboard on the compositor, and send what the hand makes.
pub(crate) fn run(
    mut keymap: Arc<Keymap>,
    inbox: Receiver<Vec<KeyboardEvent>>,
    updates: Sender<Update>,
    stop: Stop,
) {
    let mut backoff = Backoff::new(BACKOFF_START, BACKOFF_MAX);
    while !stop.stopped() {
        let held = Instant::now();
        match Virtual::connect(Arc::clone(&keymap)) {
            Ok(mut keyboard) => {
                updates.send(Update::Connected);
                let lost = loop {
                    match inbox.recv_timeout(TICK) {
                        Ok(events) => {
                            for event in &events {
                                if let KeyboardEvent::Keymap(grown) = event {
                                    keymap = Arc::clone(grown);
                                }
                            }
                            if let Err(error) = keyboard.apply(&events) {
                                break Some(error);
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            if stop.stopped() {
                                break None;
                            }
                            if let Err(error) = keyboard.roundtrip() {
                                break Some(error);
                            }
                        }
                        // The keyboard is gone: nothing more will come.
                        Err(RecvTimeoutError::Disconnected) => break None,
                    }
                };
                if let Some(error) = lost {
                    log::warn!("osk: the compositor: {error}; coming back");
                }
            }
            Err(error) => log::warn!("osk: {error}; coming back"),
        }
        updates.send(Update::Gone);
        if held.elapsed() >= Duration::from_secs(1) {
            backoff.reset();
        }
        // What was typed without a compositor is not typed late.
        while inbox.try_recv().is_ok() {}
        if stop.sleep(backoff.wait()) {
            break;
        }
    }
    updates.close();
}

/// The compositor's clock, in milliseconds: the time it stamps the keys with.
fn now_ms() -> u32 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    (now.tv_sec as u64 * 1000 + now.tv_nsec as u64 / 1_000_000) as u32
}
