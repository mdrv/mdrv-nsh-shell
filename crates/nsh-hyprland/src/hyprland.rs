//! [`Hyprland`]: the compositor's state as signals, its events as they
//! come, and a way to ask it anything.
//!
//! One thread reads the compositor's two sockets ([`crate::ipc`]) and
//! keeps a [`State`] current with a [`Tracker`]; what it learns goes
//! through a channel to a task on the engine thread, which changes the
//! signals there (they are that thread's) and tells the listeners. The
//! thread reconnects when the compositor goes away, and asks for
//! everything again when it is back.

use std::cell::{Cell, RefCell};
use std::fmt;
use std::future::Future;
use std::rc::{Rc, Weak};
use std::task::{Context, Poll};

use nsh_core::prelude::*;
use nsh_service::{Backoff, Stop};

use crate::tracker::Tracker;
use crate::{Client, Error, Event, Monitor, Sockets, State, Workspace, ipc};

/// How long to wait before trying the compositor again; it doubles up to
/// [`BACKOFF_MAX`].
const BACKOFF_START: std::time::Duration = std::time::Duration::from_millis(200);
const BACKOFF_MAX: std::time::Duration = std::time::Duration::from_secs(2);

/// What the event thread hands the engine thread.
#[derive(Debug)]
enum Update {
    /// The state as first asked for, on a connection.
    Connected(State),
    /// What a burst of events came to, with the events themselves.
    Events(Vec<Event>, State),
    /// The compositor went away; the thread tries again.
    Gone,
}

/// The state as the app reads it: one signal per list, each changing only
/// when it does.
#[derive(Clone)]
struct Ui {
    connected: Signal<bool>,
    workspaces: Signal<Vec<Workspace>>,
    clients: Signal<Vec<Client>>,
    monitors: Signal<Vec<Monitor>>,
    focused_workspace: Signal<Option<Workspace>>,
    focused_monitor: Signal<Option<Monitor>>,
    active_window: Signal<Option<Client>>,
    submap: Signal<String>,
}

impl Ui {
    fn new() -> Self {
        Self {
            connected: signal(false),
            workspaces: signal(Vec::new()),
            clients: signal(Vec::new()),
            monitors: signal(Vec::new()),
            focused_workspace: signal(None),
            focused_monitor: signal(None),
            active_window: signal(None),
            submap: signal(String::new()),
        }
    }

    /// Writes what the thread learned; equal values are left alone.
    fn set(&self, state: State) {
        let State {
            workspaces,
            clients,
            monitors,
            focused_workspace,
            focused_monitor,
            active_window,
            submap,
        } = state;
        self.workspaces.set(workspaces);
        self.clients.set(clients);
        self.monitors.set(monitors);
        self.focused_workspace.set(focused_workspace);
        self.focused_monitor.set(focused_monitor);
        self.active_window.set(active_window);
        self.submap.set(submap);
    }
}

type Listener = Rc<dyn Fn(&Event)>;
type Sender = nsh_service::Sender<Update>;

/// Hyprland as an app reads it: the compositor's state as signals, its
/// events as they come, and a way to ask it anything.
///
/// Every clone shares one connection to the compositor. The connection
/// ends with the owner it was made under, or with its last clone.
#[derive(Clone)]
pub struct Hyprland {
    inner: Rc<Inner>,
}

struct Inner {
    sockets: Sockets,
    /// What the instance takes its dispatches as, asked once at the
    /// connection ([`ipc::provider`]).
    provider: ipc::Provider,
    ui: Ui,
    listeners: Rc<RefCell<Vec<(u64, Listener)>>>,
    next_listener: Cell<u64>,
    /// Dropping it stops the event thread.
    _task: Spawned<()>,
}

impl Hyprland {
    /// Connects to the compositor that started the app
    /// ([`Sockets::from_env`]).
    pub fn connect() -> Result<Self, Error> {
        Self::to(Sockets::from_env()?)
    }

    /// Connects to the instance whose sockets are `sockets`. Call it on
    /// the engine thread, under the owner that keeps the connection (a
    /// component's body, an effect): the signals are that thread's, and
    /// the connection ends with the owner.
    ///
    /// The compositor is asked off the engine thread: the signals start
    /// empty and fill in as the answers come ([`Hyprland::connected`]
    /// turns `true` when they have).
    pub fn to(sockets: Sockets) -> Result<Self, Error> {
        if !sockets.exists() {
            return Err(Error::NotFound {
                path: sockets.requests.clone(),
            });
        }
        let (sender, receiver) = nsh_service::channel();
        let stop = run_events(sockets.clone(), sender)?;
        let provider = ipc::provider(&sockets);
        let ui = Ui::new();
        let listeners = Rc::new(RefCell::new(Vec::new()));
        let task = spawn(Deliver {
            receiver,
            ui: ui.clone(),
            listeners: Rc::clone(&listeners),
            stop,
        });
        Ok(Self {
            inner: Rc::new(Inner {
                sockets,
                provider,
                ui,
                listeners,
                next_listener: Cell::new(0),
                _task: task,
            }),
        })
    }

    /// Whether the compositor answered the last time it was asked.
    pub fn connected(&self) -> ReadSignal<bool> {
        self.inner.ui.connected.read_only()
    }

    /// The workspaces, by id; special ones are left out
    /// ([`Monitor::special`]).
    pub fn workspaces(&self) -> ReadSignal<Vec<Workspace>> {
        self.inner.ui.workspaces.read_only()
    }

    /// Every window the compositor holds, on screen or not
    /// ([`Client::is_on_screen`]).
    pub fn clients(&self) -> ReadSignal<Vec<Client>> {
        self.inner.ui.clients.read_only()
    }

    /// The monitors, by id.
    pub fn monitors(&self) -> ReadSignal<Vec<Monitor>> {
        self.inner.ui.monitors.read_only()
    }

    /// The workspace with focus.
    pub fn focused_workspace(&self) -> ReadSignal<Option<Workspace>> {
        self.inner.ui.focused_workspace.read_only()
    }

    /// The monitor with focus.
    pub fn focused_monitor(&self) -> ReadSignal<Option<Monitor>> {
        self.inner.ui.focused_monitor.read_only()
    }

    /// The window with focus, if any.
    pub fn active_window(&self) -> ReadSignal<Option<Client>> {
        self.inner.ui.active_window.read_only()
    }

    /// The keybind submap in use; empty for the default one.
    pub fn submap(&self) -> ReadSignal<String> {
        self.inner.ui.submap.read_only()
    }

    /// Everything as it is now, read without subscribing.
    pub fn state(&self) -> State {
        let ui = &self.inner.ui;
        State {
            workspaces: ui.workspaces.get_untracked(),
            clients: ui.clients.get_untracked(),
            monitors: ui.monitors.get_untracked(),
            focused_workspace: ui.focused_workspace.get_untracked(),
            focused_monitor: ui.focused_monitor.get_untracked(),
            active_window: ui.active_window.get_untracked(),
            submap: ui.submap.get_untracked(),
        }
    }

    /// Calls `listener` with every event as it comes, on the engine
    /// thread, once the signals changed. Dropping what it returns stops
    /// the listening.
    #[must_use = "dropping it stops the listening"]
    pub fn on_event(&self, listener: impl Fn(&Event) + 'static) -> Subscription {
        let id = self.inner.next_listener.get();
        self.inner.next_listener.set(id + 1);
        self.inner
            .listeners
            .borrow_mut()
            .push((id, Rc::new(listener) as Listener));
        Subscription {
            listeners: Rc::downgrade(&self.inner.listeners),
            id,
        }
    }

    /// Asks `command`, in `hyprctl`'s words (`j/workspaces`,
    /// `dispatch workspace 3`, `keyword general:gaps_out 20`), off the
    /// engine thread, and gives the whole answer: JSON for a `j/` request,
    /// `ok` or the compositor's reason otherwise.
    pub async fn request(&self, command: impl Into<String>) -> Result<String, Error> {
        let command = command.into();
        let sockets = self.inner.sockets.clone();
        let asked = command.clone();
        match blocking(move || ipc::request(&sockets, &asked)).await {
            Ok(answer) => answer,
            Err(_) => Err(Error::Cancelled { command }),
        }
    }

    /// Asks the JSON request `command` (written without its `j/`) and
    /// decodes its answer.
    pub async fn query<T: serde::de::DeserializeOwned + Send + 'static>(
        &self,
        command: impl Into<String>,
    ) -> Result<T, Error> {
        let command = command.into();
        let answer = self.request(format!("j/{command}")).await?;
        serde_json::from_str(&answer).map_err(|source| Error::BadJson { command, source })
    }

    /// Runs a dispatcher (`workspace 3`, `togglefloating`,
    /// `movefocus l`); [`Error::Refused`] carries the compositor's reason
    /// when it does not. The line after `dispatch` reaches the compositor
    /// as it is given: on an instance that takes its dispatches as Lua
    /// ([`ipc::Provider`]) that is a Lua expression, and the string forms
    /// of the dispatchers belong to the Hyprlang ones.
    pub async fn dispatch(&self, command: impl fmt::Display) -> Result<(), Error> {
        let command = format!("dispatch {command}");
        let answer = self.request(command.as_str()).await?;
        accepted(&answer, command)
    }

    /// Shows the workspace `id` or `workspace` names (or `+1`, `e-1`) on
    /// the monitor with focus. On a Lua-configured instance the dispatch
    /// goes as the focus's argument (`hl.dsp.focus`), since the instance
    /// would take the string form for a Lua expression it cannot read.
    pub async fn switch_workspace(&self, workspace: impl fmt::Display) -> Result<(), Error> {
        match self.inner.provider {
            ipc::Provider::Hyprlang => self.dispatch(format_args!("workspace {workspace}")).await,
            ipc::Provider::Lua => {
                self.dispatch(format_args!(
                    "hl.dsp.focus({{ workspace = {} }})",
                    ipc::lua_quote(&workspace.to_string())
                ))
                .await
            }
        }
    }

    /// Gives the window of `address` the focus. On a Lua-configured
    /// instance the dispatch goes as the focus's argument
    /// (`hl.dsp.focus`), since the instance would take the string form
    /// for a Lua expression it cannot read.
    pub async fn focus_window(&self, address: impl fmt::Display) -> Result<(), Error> {
        self.dispatch(format_args!("{}", self.focus_line(address)))
            .await
    }

    /// Sends the focus and comes back at once: the request runs on a
    /// thread of its own, for a caller that closes what it was doing in
    /// the same turn — an engine task spawned under it would be taken
    /// before its first poll, and the window would keep its place. A
    /// refusal or a lost compositor is only logged.
    pub fn focus_window_detached(&self, address: impl fmt::Display) {
        let command = format!("dispatch {}", self.focus_line(address));
        let sockets = self.inner.sockets.clone();
        std::thread::Builder::new()
            .name("mdrv-launch-focus".to_owned())
            .spawn(move || match ipc::request(&sockets, &command) {
                Ok(answer) => {
                    if let Err(e) = accepted(&answer, command) {
                        log::error!("focusing a window: {e}");
                    }
                }
                Err(e) => log::error!("focusing a window: {e}"),
            })
            .map_err(|e| log::error!("the focus's thread: {e}"))
            .ok();
    }

    /// The dispatch line the focus of `address` goes as: `focuswindow
    /// address:…` on a Hyprlang instance, `hl.dsp.focus({ window = … })`
    /// on a Lua one.
    fn focus_line(&self, address: impl fmt::Display) -> String {
        let target = format!("address:{address}");
        match self.inner.provider {
            ipc::Provider::Hyprlang => format!("focuswindow {target}"),
            ipc::Provider::Lua => {
                format!("hl.dsp.focus({{ window = {} }})", ipc::lua_quote(&target))
            }
        }
    }

    /// Sets a configuration `keyword` to `value` until it is reloaded.
    pub async fn keyword(&self, keyword: &str, value: impl fmt::Display) -> Result<(), Error> {
        self.dispatch(format_args!("keyword {keyword} {value}"))
            .await
    }

    /// Reloads the configuration.
    pub async fn reload(&self) -> Result<(), Error> {
        let answer = self.request("reload").await?;
        accepted(&answer, "reload".to_owned())
    }
}

/// `ok` as the compositor writes it, or its reason.
fn accepted(answer: &str, command: String) -> Result<(), Error> {
    let reply = answer.trim();
    if reply == "ok" {
        Ok(())
    } else {
        Err(Error::Refused {
            command,
            reply: reply.to_owned(),
        })
    }
}

/// A live event listener ([`Hyprland::on_event`]).
#[must_use = "dropping it stops the listening"]
pub struct Subscription {
    listeners: Weak<RefCell<Vec<(u64, Listener)>>>,
    id: u64,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(listeners) = self.listeners.upgrade() {
            listeners.borrow_mut().retain(|(id, _)| *id != self.id);
        }
    }
}

impl fmt::Debug for Subscription {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Subscription").finish_non_exhaustive()
    }
}

/// The engine thread's side: takes what the thread learned, changes the
/// signals, tells the listeners. Dropping it stops the thread.
struct Deliver {
    receiver: nsh_service::Receiver<Update>,
    ui: Ui,
    listeners: Rc<RefCell<Vec<(u64, Listener)>>>,
    stop: Stop,
}

impl Deliver {
    fn deliver(&self, update: Update) {
        match update {
            Update::Connected(state) => {
                self.ui.set(state);
                self.ui.connected.set(true);
            }
            Update::Events(events, state) => {
                self.ui.set(state);
                // A copy: a listener may stop listening (or start) as it runs.
                let listeners: Vec<Listener> = self
                    .listeners
                    .borrow()
                    .iter()
                    .map(|(_, listener)| Rc::clone(listener))
                    .collect();
                for event in &events {
                    for listener in &listeners {
                        listener(event);
                    }
                }
            }
            Update::Gone => self.ui.connected.set(false),
        }
    }
}

impl Future for Deliver {
    type Output = ();

    fn poll(self: std::pin::Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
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

/// Starts the thread that follows the compositor.
fn run_events(sockets: Sockets, sender: Sender) -> std::io::Result<Stop> {
    Stop::spawn("nsh-hyprland", move |stop| {
        let stopped = || stop.stopped();
        let mut backoff = Backoff::new(BACKOFF_START, BACKOFF_MAX);
        while !stopped() {
            let held = std::time::Instant::now();
            match listen(&sockets, &sender, &stopped) {
                Ok(()) => break,
                Err(error) => log::warn!("Hyprland's event stream ended: {error}"),
            }
            // A connection that held was no flurry of failures: wait the
            // first amount again next time.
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

/// One connection: asks for everything, then follows the events until the
/// compositor goes away (`Err`) or `stopped` says so (`Ok`).
fn listen(sockets: &Sockets, sender: &Sender, stopped: &dyn Fn() -> bool) -> Result<(), Error> {
    let mut tracker = Tracker::new();
    let mut request = |command: &str| ipc::request(sockets, command);
    tracker.refresh(&mut request)?;
    let mut stream = ipc::EventStream::connect(sockets)?;
    sender.send(Update::Connected(tracker.state().clone()));
    loop {
        match stream.next_batch(stopped)? {
            Some(events) => {
                for event in &events {
                    tracker.apply(event);
                }
                tracker.settle(&mut request)?;
                sender.send(Update::Events(events, tracker.state().clone()));
            }
            None => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    use nsh_testing::Headless;

    use super::*;
    use crate::testing::Compositor;

    static DIR: OnceLock<PathBuf> = OnceLock::new();
    static HEARD: Mutex<Vec<String>> = Mutex::new(Vec::new());

    use crate::testing::fixture as answer;

    /// A bar in miniature: the focused workspace's name and what a request
    /// answered, with every event heard.
    #[component]
    fn Probe() -> impl IntoElement {
        let hypr = Hyprland::to(Sockets::in_dir(DIR.get().unwrap())).unwrap();
        let listening = Rc::new(hypr.on_event(|event| {
            HEARD.lock().unwrap().push(event.to_string());
        }));
        let connected = hypr.connected();
        let focused = hypr.focused_workspace();
        let submap = hypr.submap();
        let asked = signal(String::new());
        spawn({
            async move {
                let workspaces: Vec<Workspace> = hypr.query("workspaces").await.unwrap();
                asked.set(
                    workspaces
                        .iter()
                        .map(|workspace| workspace.name.clone())
                        .collect::<Vec<_>>()
                        .join(","),
                );
                hypr.dispatch("workspace 2").await.unwrap();
            }
        });
        view().child(text(move || {
            let _ = &listening;
            format!(
                "{} {} {} {}",
                connected.get(),
                focused.get().map_or_else(String::new, |w| w.name),
                submap.get(),
                asked.get()
            )
        }))
    }

    fn heard() -> Vec<String> {
        HEARD.lock().unwrap().clone()
    }

    #[test]
    fn the_engine_hears_the_compositor() {
        let mut fake = Compositor::start(answer);
        DIR.set(fake.dir().to_path_buf()).unwrap();
        HEARD.lock().unwrap().clear();
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            Probe,
        >()))
        .unwrap();
        app.first_render().unwrap();

        // The thread's first answers and the task's own request.
        app.wait_for_within("true 1  1,2,special:notes", Duration::from_secs(5))
            .unwrap();
        app.wait(Duration::from_millis(100)).unwrap();

        fake.emit("submap>>resize\nworkspacev2>>2,2\n");
        app.wait_for_within("true 2 resize 1,2,special:notes", Duration::from_secs(5))
            .unwrap();
        assert_eq!(
            heard(),
            ["submap>>resize", "workspacev2>>2,2"],
            "every event reaches the listeners, in order"
        );

        // The compositor goes away and comes back: the state is asked for again.
        fake.hang_up();
        app.wait_for_within("false 2 resize 1,2,special:notes", Duration::from_secs(5))
            .unwrap();
        fake.restart(answer);
        app.wait_for_within("true 1  1,2,special:notes", Duration::from_secs(5))
            .unwrap();
        fake.emit("submap>>resize\n");
        app.wait_for_within("true 1 resize 1,2,special:notes", Duration::from_secs(5))
            .unwrap();
        assert_eq!(heard().last().map(String::as_str), Some("submap>>resize"));

        // The engine going away stops the thread.
        let started = Instant::now();
        drop(app);
        while !fake.event_clients_closed() {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "the reader is still reading"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    static FOCUS_HYPRLANG: OnceLock<PathBuf> = OnceLock::new();
    static FOCUS_LUA: OnceLock<PathBuf> = OnceLock::new();

    /// Asks for a window's focus, once there is a compositor.
    #[component]
    fn HyprlangFocusProbe() -> impl IntoElement {
        let hypr = Hyprland::to(Sockets::in_dir(FOCUS_HYPRLANG.get().unwrap())).unwrap();
        let connected = hypr.connected();
        spawn(async move {
            hypr.focus_window("0xabc").await.unwrap();
        });
        view().child(text(move || connected.get().to_string()))
    }

    /// Asks for a window's focus, once there is a compositor.
    #[component]
    fn LuaFocusProbe() -> impl IntoElement {
        let hypr = Hyprland::to(Sockets::in_dir(FOCUS_LUA.get().unwrap())).unwrap();
        let connected = hypr.connected();
        spawn(async move {
            hypr.focus_window("0xabc").await.unwrap();
        });
        view().child(text(move || connected.get().to_string()))
    }

    /// A compositor configured by `provider` (`configProvider:` in its
    /// `systeminfo`), the rest as the fixtures answer.
    fn compositor_by(provider: &'static str) -> Compositor {
        Compositor::start(move |command: &str| match command {
            "systeminfo" => format!("config by something\nconfigProvider: {provider}\n"),
            other => answer(other),
        })
    }

    /// Pumps `tick` until `fake` heard a dispatch.
    fn until_dispatched(fake: &Compositor, mut tick: impl FnMut(Duration)) {
        let started = Instant::now();
        while !fake
            .asked()
            .iter()
            .any(|asked| asked.starts_with("dispatch "))
        {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "the focus was never asked for"
            );
            tick(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_focus_reaches_a_hyprlang_instance_in_its_own_words() {
        let fake = compositor_by("hyprlang");
        FOCUS_HYPRLANG.set(fake.dir().to_path_buf()).ok().unwrap();
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            HyprlangFocusProbe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        until_dispatched(&fake, |wait| app.wait(wait).unwrap());
        let asked = fake.asked();
        assert!(
            asked
                .iter()
                .any(|asked| asked == "dispatch focuswindow address:0xabc"),
            "{asked:?}"
        );
    }

    #[test]
    fn a_focus_reaches_a_lua_instance_in_its_own_words() {
        let fake = compositor_by("lua");
        FOCUS_LUA.set(fake.dir().to_path_buf()).ok().unwrap();
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            LuaFocusProbe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        until_dispatched(&fake, |wait| app.wait(wait).unwrap());
        let asked = fake.asked();
        assert!(
            asked
                .iter()
                .any(|asked| asked == "dispatch hl.dsp.focus({ window = \"address:0xabc\" })"),
            "{asked:?}"
        );
    }
}
