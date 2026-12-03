//! The signals, and the setters the engine hands to a thread.

use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc;

use nsh_core::prelude::*;
use nsh_service::Deliver;

use crate::model::Sinks;

/// One change to ask `pactl` for: a volume, a mute, the default sink.
#[derive(Debug)]
enum Set {
    /// The sink's volume, as a percent of 100%.
    Volume(String, i32),
    /// The sink's mute, on or off.
    Mute(String, bool),
    /// The sink all sounds go to.
    Default(String),
}

/// What a set turns into, on the setter's thread: one `pactl` at a
/// time, the last of each sink's asks kept (a slider's drag does not
/// queue a volume for every stop on its way).
fn asks(pending: Vec<Set>) -> Vec<Set> {
    let mut volumes: Vec<(String, i32)> = Vec::new();
    let mut mutes: Vec<(String, bool)> = Vec::new();
    let mut default: Option<String> = None;
    for set in pending {
        match set {
            Set::Volume(sink, percent) => match volumes.iter_mut().find(|(s, _)| s == &sink) {
                Some(kept) => kept.1 = percent,
                None => volumes.push((sink, percent)),
            },
            Set::Mute(sink, mute) => match mutes.iter_mut().find(|(s, _)| s == &sink) {
                Some(kept) => kept.1 = mute,
                None => mutes.push((sink, mute)),
            },
            Set::Default(sink) => default = Some(sink),
        }
    }
    let mut sets: Vec<Set> = volumes
        .into_iter()
        .map(|(sink, percent)| Set::Volume(sink, percent))
        .collect();
    sets.extend(mutes.into_iter().map(|(sink, mute)| Set::Mute(sink, mute)));
    if let Some(sink) = default {
        sets.push(Set::Default(sink));
    }
    sets
}

/// The setters' thread: takes the asks, coalesces them, runs `pactl`.
fn setter(inbox: mpsc::Receiver<Set>) {
    while let Ok(first) = inbox.recv() {
        let mut pending = vec![first];
        while let Ok(more) = inbox.try_recv() {
            pending.push(more);
        }
        for set in asks(pending) {
            let outcome = match set {
                Set::Volume(sink, percent) => Command::new("pactl")
                    .args(["set-sink-volume", &sink, &format!("{percent}%")])
                    .output(),
                Set::Mute(sink, mute) => Command::new("pactl")
                    .args(["set-sink-mute", &sink, if mute { "1" } else { "0" }])
                    .output(),
                Set::Default(sink) => Command::new("pactl")
                    .args(["set-default-sink", &sink])
                    .output(),
            };
            if let Err(error) = outcome {
                log::warn!("osk: the sink's ask was not heard: {error}");
            }
        }
    }
}

/// The signals, shared by the handle and the task that fills them.
#[derive(Clone)]
struct Ui {
    connected: Signal<bool>,
    sinks: Signal<Sinks>,
}

impl Ui {
    fn deliver(&self, update: Sinks) {
        let gone = update.list.is_empty();
        self.sinks.set(update);
        self.connected.set(!gone);
    }
}

/// The machine's sounds' ways out as PipeWire keeps them, as signals,
/// with the asks a card's slider and taps turn into.
///
/// Call [`Audio::connect`] on the engine thread, under the owner that
/// keeps it (a component's body, an effect): the signals are that
/// thread's, and the listener ends with the owner. [`Audio::sinks`]
/// holds the sinks and the default one's name;
/// [`Audio::connected`] turns `true` when `pactl` has answered.
#[derive(Clone)]
pub struct Audio {
    inner: Rc<Inner>,
}

struct Inner {
    ui: Ui,
    /// The setters' inbox; its thread ends when the face does.
    _sets: mpsc::Sender<Set>,
    /// Dropping it stops the listener.
    _task: Spawned<()>,
}

impl std::fmt::Debug for Audio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Audio")
            .field("connected", &self.connected().get_untracked())
            .field("sinks", &self.sinks().get_untracked().list.len())
            .finish()
    }
}

impl Audio {
    /// Connects to the sound daemon.
    pub fn connect() -> std::io::Result<Self> {
        let (sender, receiver) = nsh_service::channel();
        let stop = nsh_dbus::follow(
            "nsh-audio",
            None,
            |_, sender, stopped| Box::pin(crate::listen::listen(None, sender, stopped)),
            Sinks::gone(),
            sender,
        )?;
        let ui = Ui {
            connected: signal(false),
            sinks: signal(Sinks::gone()),
        };
        let apply_ui = ui.clone();
        let task = spawn(Deliver {
            receiver,
            apply: Rc::new(move |update| apply_ui.deliver(update)),
            stop,
        });
        let (_sets, join) = mpsc::channel();
        let _sets = _sets;
        std::thread::Builder::new()
            .name("nsh-audio-set".to_owned())
            .spawn(move || setter(join))?;
        Ok(Self {
            inner: Rc::new(Inner {
                ui,
                _sets,
                _task: task,
            }),
        })
    }

    /// Whether the daemon answered.
    pub fn connected(&self) -> ReadSignal<bool> {
        self.inner.ui.connected.read_only()
    }

    /// The sinks, and the default one's name among them.
    pub fn sinks(&self) -> ReadSignal<Sinks> {
        self.inner.ui.sinks.read_only()
    }

    /// Asks a sink's volume, as a fraction of 100% (a drag sends many;
    /// the last of each sink is the one that lands).
    pub fn set_volume(&self, sink: &str, volume: f32) {
        let percent = (volume * 100.0).round().clamp(0.0, 150.0) as i32;
        let _ = self.inner._sets.send(Set::Volume(sink.to_owned(), percent));
    }

    /// Asks a sink's mute, on or off.
    pub fn set_mute(&self, sink: &str, mute: bool) {
        let _ = self.inner._sets.send(Set::Mute(sink.to_owned(), mute));
    }

    /// Asks that all sounds go to this sink.
    pub fn set_default(&self, sink: &str) {
        let _ = self.inner._sets.send(Set::Default(sink.to_owned()));
    }
}

#[cfg(feature = "testing")]
pub mod testing {
    //! A face that answers without a daemon: the sinks the test says,
    //! the asks a test reads back.

    use super::{Audio, Inner, Set, Ui};
    use crate::model::Sinks;
    use nsh_core::prelude::*;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};

    /// The asks a test's face has been handed, in order.
    #[derive(Debug, Clone, PartialEq)]
    pub enum Asked {
        /// The sink's volume, as a percent of 100%.
        Volume(String, i32),
        /// The sink's mute.
        Mute(String, bool),
        /// The sink all sounds go to.
        Default(String),
    }

    /// An [`Audio`] that starts at `sinks` and never connects a
    /// listener; what its setters are asked goes to [`Asked`].
    pub fn audio(sinks: Sinks) -> (Audio, Arc<Mutex<Vec<Asked>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let read = Arc::clone(&asked);
        let (sender, inbox) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("nsh-audio-set".to_owned())
            .spawn(move || {
                while let Ok(set) = inbox.recv() {
                    let mut asks = read.lock().unwrap();
                    match set {
                        Set::Volume(sink, percent) => asks.push(Asked::Volume(sink, percent)),
                        Set::Mute(sink, mute) => asks.push(Asked::Mute(sink, mute)),
                        Set::Default(sink) => asks.push(Asked::Default(sink)),
                    }
                }
            })
            .expect("the setter's thread starts");
        let face = Audio {
            inner: Rc::new(Inner {
                ui: Ui {
                    connected: signal(true),
                    sinks: signal(sinks),
                },
                _sets: sender,
                _task: spawn(async {}),
            }),
        };
        (face, asked)
    }
}
