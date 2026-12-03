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
use wayland_protocols_misc::zwp_input_method_v2::client::{
    zwp_input_method_manager_v2::{Event as ManagerEvent, ZwpInputMethodManagerV2},
    zwp_input_method_v2::{Event as MethodEvent, ZwpInputMethodV2},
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
    /// The input method, when the compositor offers the protocol.
    im: Option<ZwpInputMethodV2>,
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
        let mut client = Client {
            im_pending: false,
            im_active: false,
            im_dones: 0,
        };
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
        // The input method types what no keymap holds. The compositor
        // without the protocol leaves the keys of the keyboard the only
        // path, as a seat without text inputs leaves the method idle.
        let im = (|| {
            let name = ZwpInputMethodManagerV2::interface().name;
            let offered = globals
                .contents()
                .with_list(|list| list.iter().any(|global| global.interface == name));
            if !offered {
                return None;
            }
            let manager = globals
                .bind::<ZwpInputMethodManagerV2, _, _>(&handle, 1..=1, ())
                .ok()?;
            Some(manager.get_input_method(&seat, &handle, ()))
        })();
        let mut device = Self {
            connection,
            queue,
            client,
            keyboard,
            keymap: Arc::clone(&keymap),
            masks: 0,
            im,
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
                KeyboardEvent::Text(text) => {
                    // The method inactive swallows the string by the
                    // protocol's serial rule, and the hand that chose it
                    // has the keys as its way back; nothing is asked here.
                    let Some(im) = &self.im else {
                        continue;
                    };
                    im.commit_string(text.to_owned());
                    im.commit(self.client.im_dones);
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
        if let Some(im) = &self.im {
            im.destroy();
        }
        self.keyboard.destroy();
        let _ = self.connection.flush();
    }
}

/// The keyboard's state on the connection: what the input method said.
struct Client {
    /// What activate and deactivate last said, waiting for done.
    im_pending: bool,
    /// What done applied so far.
    im_active: bool,
    /// The done events so far: the serial a commit names.
    im_dones: u32,
}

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

impl Dispatch<ZwpInputMethodManagerV2, ()> for Client {
    fn event(
        _: &mut Self,
        _: &ZwpInputMethodManagerV2,
        _: ManagerEvent,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpInputMethodV2, ()> for Client {
    fn event(
        state: &mut Self,
        _: &ZwpInputMethodV2,
        event: MethodEvent,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            MethodEvent::Activate => state.im_pending = true,
            MethodEvent::Deactivate => state.im_pending = false,
            MethodEvent::Done => {
                state.im_active = state.im_pending;
                state.im_dones += 1;
            }
            MethodEvent::Unavailable => {
                // Another method holds the seat, or the seat is gone:
                // the method is inert from here on.
                state.im_pending = false;
                state.im_active = false;
                state.im_dones = 0;
            }
            _ => {}
        }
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
    // What a grow left behind: the keys that follow its keymap travel on
    // the device born with that map.
    let mut replay: Option<Vec<KeyboardEvent>> = None;
    let mut regrown = false;
    while !stop.stopped() {
        let held = Instant::now();
        match Virtual::connect(Arc::clone(&keymap)) {
            Ok(mut keyboard) => {
                updates.send(Update::Connected);
                let mut im_active = false;
                let lost: Option<Option<Error>> = loop {
                    if let Some(events) = replay.take() {
                        // The grow's keys belong to the fresh device, born
                        // already carrying the new map.
                        if let Err(error) = keyboard.apply(&events) {
                            break Some(Some(error));
                        }
                        continue;
                    }
                    match inbox.recv_timeout(TICK) {
                        Ok(events) => {
                            for event in &events {
                                if let KeyboardEvent::Keymap(grown) = event {
                                    keymap = Arc::clone(grown);
                                }
                            }
                            // A keymap that changes on a device alive raced
                            // the seat's readers: the compositor tells its
                            // clients the device's first map only, so every
                            // key of a later growth lands as a symbol the
                            // client cannot say. A device born with the map
                            // has it told whole, every time: the grow remakes
                            // the keyboard, and this batch's keys follow on
                            // the fresh one.
                            if let Some(index) = events
                                .iter()
                                .position(|event| matches!(event, KeyboardEvent::Keymap(_)))
                            {
                                let (head, tail) = events.split_at(index + 1);
                                // What came before still speaks the old map's
                                // language; the rest travels.
                                let _ = keyboard.apply(head);
                                replay = Some(tail.to_vec());
                                regrown = true;
                                break None;
                            }
                            if let Err(error) = keyboard.apply(&events) {
                                break Some(Some(error));
                            }
                            // The method's activation rides on the client's
                            // text input: the hand that picks an emoji wants
                            // to know which of its two paths is live.
                            if keyboard.client.im_active != im_active {
                                im_active = keyboard.client.im_active;
                                updates.send(Update::ImActive(im_active));
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            if stop.stopped() {
                                break Some(None);
                            }
                            if let Err(error) = keyboard.roundtrip() {
                                break Some(Some(error));
                            }
                        }
                        // The keyboard is gone: nothing more will come.
                        Err(RecvTimeoutError::Disconnected) => break Some(None),
                    }
                };
                if let Some(error) = lost.flatten() {
                    log::warn!("osk: the compositor: {error}; coming back");
                }
            }
            Err(error) => log::warn!("osk: {error}; coming back"),
        }
        // The remake is not a loss: the seat keeps its client and the
        // wire keeps its words. Nothing of what comes next is stale.
        if regrown {
            regrown = false;
            continue;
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
