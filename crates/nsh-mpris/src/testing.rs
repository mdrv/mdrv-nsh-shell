//! A player on a bus of its own, for the tests of apps that show media.
//!
//! Enabled by the crate's `testing` feature: start a
//! [`FakePlayer`](FakePlayer::start), give its address to
//! [`Mpris::to`](crate::Mpris::to), and change what it plays with
//! [`FakePlayer::set`]; the calls it received are in
//! [`FakePlayer::calls`].

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::str::FromStr;
use std::sync::{Arc, Mutex};

use zbus::zvariant::{ObjectPath, OwnedValue, Value};

use crate::model::{PATH, PLAYER, PREFIX};

/// What the fake player plays.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct State {
    /// `PlaybackStatus`: `Playing`, `Paused` or `Stopped`.
    pub playback: String,
    /// `xesam:title`.
    pub title: String,
    /// `xesam:artist`.
    pub artist: String,
    /// `mpris:length`, in microseconds.
    pub length: i64,
    /// `Position`, in microseconds.
    pub position: i64,
    /// `Volume`.
    pub volume: f64,
    /// `CanPause`.
    pub can_pause: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            playback: "Playing".into(),
            title: "Song".into(),
            artist: "Nobody".into(),
            length: 180_000_000,
            position: 30_000_000,
            volume: 0.7,
            can_pause: true,
        }
    }
}

type Error = Box<dyn std::error::Error + Send + Sync>;

/// An MPRIS player on a session bus: a private one (a `dbus-daemon` of
/// its own) with [`FakePlayer::start`], the environment's with
/// [`FakePlayer::session`]. What it plays is [`State`], and it answers
/// the calls as the spec says, remembering them.
pub struct FakePlayer {
    /// The bus's address, for [`crate::Mpris::to`].
    pub address: String,
    daemon: Option<Child>,
    executor: Option<std::thread::JoinHandle<()>>,
    stop: nsh_service::Sender<()>,
    connection: zbus::Connection,
    state: Arc<Mutex<State>>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl FakePlayer {
    /// Starts the bus and the player, named `org.mpris.MediaPlayer2.<name>`.
    pub fn start(name: &str) -> Result<Self, Error> {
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
        let mut player = Self::open(Some(address), name)?;
        player.daemon = Some(daemon);
        Ok(player)
    }

    /// The player on the session bus the environment names, where a
    /// real one is: for trying an app against it by hand.
    pub fn session(name: &str) -> Result<Self, Error> {
        Self::open(None, name)
    }

    fn open(address: Option<String>, name: &str) -> Result<Self, Error> {
        // The connection's tasks need a thread that drives them: this
        // one waits for nothing until the player is dropped.
        let (stop, mut stopped) = nsh_service::channel();
        let executor = std::thread::Builder::new()
            .name("nsh-mpris-fake".into())
            .spawn(move || {
                async_io::block_on(stopped.next());
            })?;

        let state = Arc::new(Mutex::new(State::default()));
        let calls = Arc::new(Mutex::new(Vec::new()));
        let connection = async_io::block_on(async {
            let connection = match &address {
                Some(address) => {
                    zbus::connection::Builder::address(zbus::Address::from_str(address)?)?
                        .build()
                        .await?
                }
                None => zbus::connection::Builder::session()?.build().await?,
            };
            connection
                .object_server()
                .at(
                    PATH,
                    Player {
                        connection: connection.clone(),
                        state: state.clone(),
                        calls: calls.clone(),
                    },
                )
                .await?;
            connection.object_server().at(PATH, Root).await?;
            connection.request_name(format!("{PREFIX}{name}")).await?;
            Ok::<_, zbus::Error>(connection)
        })?;

        Ok(Self {
            address: address.unwrap_or_default(),
            daemon: None,
            executor: Some(executor),
            stop,
            connection,
            state,
            calls,
        })
    }

    /// The bus's address, for [`crate::Mpris::to`].
    pub fn address(&self) -> &str {
        &self.address
    }

    /// What it plays now.
    pub fn state(&self) -> State {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The methods it was called by, in order (`PlayPause`, `Next`, ...).
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Forgets the calls it remembers.
    pub fn forget_calls(&self) {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// Makes it play `state`, and tells the bus what changed in it
    /// (`PropertiesChanged`, as a player does).
    pub fn set(&self, state: State) {
        let mut changed: Vec<(&str, OwnedValue)> = Vec::new();
        {
            let mut current = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let track_moved = current.title != state.title
                || current.artist != state.artist
                || current.length != state.length;
            if current.playback != state.playback {
                changed.push((
                    "PlaybackStatus",
                    Value::from(state.playback.clone()).try_to_owned().unwrap(),
                ));
            }
            if track_moved {
                changed.push((
                    "Metadata",
                    Value::from(metadata(&state)).try_to_owned().unwrap(),
                ));
            }
            if current.volume != state.volume {
                changed.push(("Volume", Value::from(state.volume).try_to_owned().unwrap()));
            }
            if current.can_pause != state.can_pause {
                changed.push((
                    "CanPause",
                    Value::from(state.can_pause).try_to_owned().unwrap(),
                ));
            }
            *current = state;
        }
        if changed.is_empty() {
            return;
        }
        emit(&self.connection, changed);
    }

    /// Leaves the bus as a quitting player does: its name goes, the
    /// bus stays.
    pub fn quit(&self) {
        let connection = self.connection.clone();
        let _ = async_io::block_on(connection.close());
    }

    /// Jumps to `position` and tells the bus it did (`Seeked`).
    pub fn seek(&self, position: i64) {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .position = position;
        async_io::block_on(async {
            let _ = self
                .connection
                .emit_signal(None::<&str>, PATH, PLAYER, "Seeked", &(position,))
                .await;
        });
    }
}

impl Drop for FakePlayer {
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

/// The track's metadata, as the interface answers it.
fn metadata(state: &State) -> HashMap<String, OwnedValue> {
    HashMap::from([
        (
            "mpris:trackid".to_owned(),
            Value::ObjectPath(ObjectPath::try_from("/fake/1").unwrap())
                .try_to_owned()
                .unwrap(),
        ),
        (
            "mpris:length".to_owned(),
            Value::from(state.length).try_to_owned().unwrap(),
        ),
        (
            "xesam:title".to_owned(),
            Value::from(state.title.clone()).try_to_owned().unwrap(),
        ),
        (
            "xesam:artist".to_owned(),
            Value::from(vec![state.artist.clone()])
                .try_to_owned()
                .unwrap(),
        ),
    ])
}

/// The player as the bus sees it: its state behind the mutex the tests
/// hold, its calls behind another.
struct Player {
    connection: zbus::Connection,
    state: Arc<Mutex<State>>,
    calls: Arc<Mutex<Vec<String>>>,
}

macro_rules! player_call {
    ($self:ident, $name:expr) => {{
        $self
            .calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push($name.to_owned());
    }};
}

/// Tells the bus that `changed` changed, as a player does.
fn emit(
    connection: &zbus::Connection,
    changed: impl IntoIterator<Item = (&'static str, OwnedValue)>,
) {
    let changed: HashMap<String, OwnedValue> = changed
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect();
    let _ = async_io::block_on(connection.emit_signal(
        None::<&str>,
        PATH,
        "org.freedesktop.DBus.Properties",
        "PropertiesChanged",
        &(PLAYER.to_owned(), changed, Vec::<String>::new()),
    ));
}

impl Player {
    /// Records the call and the new status, and tells the bus. The
    /// emission needs the executor, not this thread: its own.
    fn plays(&mut self, call: &'static str, playback: &'static str) {
        player_call!(self, call);
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .playback = playback.into();
        let connection = self.connection.clone();
        let value: OwnedValue = Value::from(playback).try_to_owned().unwrap();
        std::thread::spawn(move || emit(&connection, [("PlaybackStatus", value)]));
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn next(&mut self) {
        player_call!(self, "Next");
    }

    fn previous(&mut self) {
        player_call!(self, "Previous");
    }

    fn pause(&mut self) {
        self.plays("Pause", "Paused");
    }

    fn play_pause(&mut self) {
        let paused = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .playback
            == "Playing";
        self.plays("PlayPause", if paused { "Paused" } else { "Playing" });
    }

    fn stop(&mut self) {
        self.plays("Stop", "Stopped");
    }

    fn play(&mut self) {
        self.plays("Play", "Playing");
    }

    fn seek(&mut self, offset: i64) {
        player_call!(self, "Seek");
        let moved = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.position += offset;
            state.position
        };
        let connection = self.connection.clone();
        std::thread::spawn(move || {
            let _ = async_io::block_on(connection.emit_signal(
                None::<&str>,
                PATH,
                PLAYER,
                "Seeked",
                &(moved,),
            ));
        });
    }

    fn set_position(&mut self, _track_id: ObjectPath<'_>, position: i64) {
        player_call!(self, "SetPosition");
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .position = position;
    }

    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .playback
            .clone()
    }

    #[zbus(property)]
    fn loop_status(&self) -> String {
        "None".into()
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn shuffle(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        metadata(&self.state.lock().unwrap_or_else(|e| e.into_inner()))
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).volume
    }

    #[zbus(property)]
    fn position(&self) -> i64 {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .position
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .can_pause
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

/// The root interface, on the same path: who the player is. (A type
/// carries one interface, so this is the player's other half.)
struct Root;

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn identity(&self) -> String {
        "Fake Player".into()
    }

    #[zbus(property)]
    fn desktop_entry(&self) -> String {
        "fake".into()
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(property)]
    fn fullscreen(&self) -> bool {
        false
    }
}
