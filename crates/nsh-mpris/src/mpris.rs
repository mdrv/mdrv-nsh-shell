//! MPRIS as nsh signals: the players on the session bus, and the calls a
//! bar makes on them.

use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

use nsh_core::prelude::*;

use crate::Error;
use crate::bus::{self, Update};
use crate::model::Player;

/// The signals, shared by the handle and the task that fills them.
#[derive(Clone)]
struct Ui {
    connected: Signal<bool>,
    players: Signal<Vec<Player>>,
}

impl Ui {
    fn set(&self, players: Vec<Player>) {
        self.players.set(players);
    }
}

/// The players on the session bus, as signals.
///
/// Call [`Mpris::connect`] on the engine thread, under the owner that
/// keeps it (a component's body, an effect): the signals are that
/// thread's, and the listener ends with the owner. The bus is asked off
/// the engine thread: [`Mpris::connected`] turns `true` when it has
/// answered.
///
/// ```ignore
/// let mpris = Mpris::connect()?;
/// let active = mpris.active_player();
/// // in a module: `active.with(Option::is_some)` to show the media button.
/// ```
#[derive(Clone)]
pub struct Mpris {
    inner: Rc<Inner>,
}

struct Inner {
    ui: Ui,
    /// The player a bar shows, from the players.
    active: Memo<Option<Player>>,
    /// A bus other than the session one (tests).
    address: Option<String>,
    /// Dropping it stops the listener.
    _task: Spawned<()>,
}

impl std::fmt::Debug for Mpris {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mpris")
            .field("connected", &self.connected().get_untracked())
            .field("players", &self.players().get_untracked().len())
            .finish()
    }
}

impl Mpris {
    /// Connects to the session bus.
    pub fn connect() -> Result<Self, Error> {
        if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
            return Err(Error::NoSessionBus(
                "DBUS_SESSION_BUS_ADDRESS is not set".into(),
            ));
        }
        Self::start(None)
    }

    /// Connects to the bus at `address` (a private one under test).
    pub fn to(address: &str) -> Result<Self, Error> {
        Self::start(Some(address.to_owned()))
    }

    fn start(address: Option<String>) -> Result<Self, Error> {
        let (sender, receiver) = nsh_service::channel();
        let stop = run_events(address.clone(), sender)?;
        let ui = Ui {
            connected: signal(false),
            players: signal(Vec::new()),
        };
        let task = spawn(Deliver {
            receiver,
            ui: ui.clone(),
            stop,
        });
        let active = Self::pick(ui.players);
        Ok(Self {
            inner: Rc::new(Inner {
                ui,
                active,
                address,
                _task: task,
            }),
        })
    }

    /// Whether the bus answered.
    pub fn connected(&self) -> ReadSignal<bool> {
        self.inner.ui.connected.read_only()
    }

    /// The players, by name.
    pub fn players(&self) -> ReadSignal<Vec<Player>> {
        self.inner.ui.players.read_only()
    }

    /// The active player: the one playing last, else the first, else
    /// `None` when no player is on the bus.
    pub fn active_player(&self) -> Memo<Option<Player>> {
        self.inner.active
    }

    /// The player a bar shows: the one playing last, else the first.
    fn pick(players: Signal<Vec<Player>>) -> Memo<Option<Player>> {
        computed(move || {
            let players = players.get();
            players
                .iter()
                .filter(|p| p.playback == crate::model::Playback::Playing)
                .max_by_key(|p| p.playing_since)
                .or_else(|| players.first())
                .cloned()
        })
    }

    /// Calls `method` on `player` (`PlayPause`, `Next`, `Previous`,
    /// `Play`, `Pause`, `Stop`) with no argument, off the engine thread.
    pub async fn call(&self, player: &str, method: &str) -> Result<(), Error> {
        self.call_with(player, method, &()).await
    }

    /// Toggles playing.
    pub async fn play_pause(&self, player: &str) -> Result<(), Error> {
        self.call(player, "PlayPause").await
    }

    /// The next track.
    pub async fn next(&self, player: &str) -> Result<(), Error> {
        self.call(player, "Next").await
    }

    /// The previous track.
    pub async fn previous(&self, player: &str) -> Result<(), Error> {
        self.call(player, "Previous").await
    }

    /// Plays.
    pub async fn play(&self, player: &str) -> Result<(), Error> {
        self.call(player, "Play").await
    }

    /// Pauses.
    pub async fn pause(&self, player: &str) -> Result<(), Error> {
        self.call(player, "Pause").await
    }

    /// Stops.
    pub async fn stop(&self, player: &str) -> Result<(), Error> {
        self.call(player, "Stop").await
    }

    /// Seeks by `offset` (negative to go back).
    pub async fn seek(&self, player: &str, offset: std::time::Duration) -> Result<(), Error> {
        let micros = offset.as_micros() as i64;
        self.call_with(player, "Seek", (micros,)).await
    }

    /// Jumps to `position` in the track `track_id` names.
    pub async fn set_position(
        &self,
        player: &str,
        track_id: &str,
        position: std::time::Duration,
    ) -> Result<(), Error> {
        let Some(track) = crate::decode::track_path(track_id) else {
            return Err(Error::BadProperty {
                player: player.to_owned(),
                property: "mpris:trackid".to_owned(),
            });
        };
        let micros = position.as_micros() as i64;
        self.call_with(player, "SetPosition", (track, micros)).await
    }

    async fn call_with<
        B: zbus::zvariant::DynamicType
            + zbus::export::serde::Serialize
            + std::fmt::Debug
            + Send
            + 'static,
    >(
        &self,
        player: &str,
        method: &str,
        body: B,
    ) -> Result<(), Error> {
        let address = self.inner.address.clone();
        let asked = player.to_owned();
        let call_player = asked.clone();
        let call_method = method.to_owned();
        let reply =
            blocking(move || bus::call(address.as_deref(), &call_player, &call_method, &body))
                .await
                .map_err(|_| Error::Cancelled)??;
        // The blocking proxy hands an error reply over as a message too.
        if let Some(name) = reply.header().error_name() {
            if bus::gone(name) {
                return Err(Error::PlayerGone { player: asked });
            }
            return Err(Error::Refused {
                player: asked,
                method: method.to_owned(),
            });
        }
        Ok(())
    }
}

/// The engine thread's side: takes what the listener learned and sets
/// the signals. Dropping it stops the listener.
struct Deliver {
    receiver: nsh_service::Receiver<Update>,
    ui: Ui,
    stop: nsh_service::Stop,
}

impl Deliver {
    fn deliver(&self, update: Update) {
        match update {
            Update::Connected(players) => {
                self.ui.set(players);
                self.ui.connected.set(true);
            }
            Update::Players(players) => self.ui.set(players),
            Update::Gone => {
                self.ui.set(Vec::new());
                self.ui.connected.set(false);
            }
        }
    }
}

impl Future for Deliver {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        loop {
            match this.receiver.poll_next(cx) {
                Poll::Ready(Some(update)) => this.deliver(update),
                Poll::Ready(None) => return Poll::Ready(()),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

impl Drop for Deliver {
    fn drop(&mut self) {
        self.stop.stop();
    }
}

/// Starts the thread that follows the bus, trying again when it goes.
fn run_events(
    address: Option<String>,
    sender: nsh_service::Sender<Update>,
) -> std::io::Result<nsh_service::Stop> {
    nsh_service::Stop::spawn("nsh-mpris", move |stop| {
        let mut backoff = nsh_service::Backoff::new(BACKOFF_START, BACKOFF_MAX);
        while !stop.stopped() {
            let held = std::time::Instant::now();
            let outcome =
                async_io::block_on(bus::listen(address.as_deref(), &sender, &|| stop.stopped()));
            match outcome {
                Ok(()) => break,
                Err(error) => log::warn!("MPRIS: the session bus went away: {error}"),
            }
            if held.elapsed() >= std::time::Duration::from_secs(1) {
                backoff.reset();
            }
            sender.send(Update::Gone);
            if stop.sleep(backoff.wait()) {
                break;
            }
        }
        sender.close();
    })
}

/// How long to wait before asking the bus again, first and at most.
const BACKOFF_START: std::time::Duration = std::time::Duration::from_millis(200);
const BACKOFF_MAX: std::time::Duration = std::time::Duration::from_secs(2);

#[cfg(test)]
mod tests {
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};

    use nsh_testing::Headless;

    use super::*;
    use crate::testing::FakePlayer;

    static ADDRESS: OnceLock<String> = OnceLock::new();
    const FAKE: &str = "org.mpris.MediaPlayer2.fake";
    const WAIT: Duration = Duration::from_secs(10);

    /// Shows the bus, the players and the active player's track; its
    /// `Play` text toggles the fake player.
    #[component]
    fn Probe() -> impl IntoElement {
        let shown = signal(String::new());
        if let Ok(mpris) = Mpris::to(ADDRESS.get().unwrap()) {
            let connected = mpris.connected();
            let players = mpris.players();
            let active = mpris.active_player();
            effect(move || {
                let names: Vec<String> = players
                    .get()
                    .iter()
                    .map(|p| p.short_name().to_owned())
                    .collect();
                let track = active.with(|a| a.as_ref().and_then(|p| p.track_label()));
                shown.set(format!(
                    "{}|{}|{:?}|{}",
                    connected.get(),
                    names.join(","),
                    track,
                    active.with(|a| a
                        .as_ref()
                        .map(|p| p.playback.to_string())
                        .unwrap_or_default())
                ));
            });
            view()
                .flex()
                .flex_col()
                .child(text(move || shown.get()))
                .child(view().child(text("Play")).on_press(move || {
                    let mpris = mpris.clone();
                    spawn(async move {
                        let _ = mpris.play_pause(FAKE).await;
                    });
                }))
        } else {
            view().child(text("no bus"))
        }
    }

    fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < WAIT, "{what} took too long");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn the_engine_hears_a_player_come_change_and_go() {
        let fake = FakePlayer::start("fake").unwrap();
        ADDRESS.set(fake.address.clone()).unwrap();
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            Probe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        app.wait_for_within("true|fake|Some(\"Nobody - Song\")|Playing", WAIT)
            .unwrap();
        assert!(fake.calls().is_empty(), "nothing was asked yet");

        app.press("Play").unwrap();
        wait_until("the player heard PlayPause", || {
            fake.calls() == ["PlayPause"]
        });
        app.wait_for_within("true|fake|Some(\"Nobody - Song\")|Paused", WAIT)
            .unwrap();

        fake.set(crate::testing::State {
            title: "Other".into(),
            playback: "Paused".into(),
            ..Default::default()
        });
        app.wait_for_within("true|fake|Some(\"Nobody - Other\")|Paused", WAIT)
            .unwrap();

        fake.quit();
        app.wait_for_within("true||None|", WAIT).unwrap();

        drop(fake);
        app.wait_for_within("false||None|", WAIT).unwrap();
        drop(app);
    }
}
