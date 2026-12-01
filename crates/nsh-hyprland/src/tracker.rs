//! What the events change: the compositor's state, kept current.
//!
//! The tracker starts from what the request socket answers
//! ([`Tracker::refresh`]) and applies the event stream to it
//! ([`Tracker::apply`]). Events carry little (a name, an address), so
//! most only mark a list as stale; [`Tracker::settle`] asks for the stale
//! lists again, once per batch of events. The [`State`] stays whole: an
//! app reading it never merges an event in itself.

use std::collections::HashSet;

use serde::de::DeserializeOwned;

use crate::event::name;
use crate::{Client, Error, Event, Monitor, Workspace};

/// Everything the tracker knows about the compositor.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct State {
    /// The workspaces, by id; special ones are left out ([`Monitor::special`]).
    pub workspaces: Vec<Workspace>,
    /// Every window the compositor holds, on screen or not
    /// ([`Client::is_on_screen`]).
    pub clients: Vec<Client>,
    /// The monitors, by id.
    pub monitors: Vec<Monitor>,
    /// The workspace with focus.
    pub focused_workspace: Option<Workspace>,
    /// The monitor with focus.
    pub focused_monitor: Option<Monitor>,
    /// The window with focus, if any.
    pub active_window: Option<Client>,
    /// The keybind submap in use; empty for the default one.
    pub submap: String,
}

impl State {
    /// The workspace `id`, if it exists.
    pub fn workspace(&self, id: i64) -> Option<&Workspace> {
        self.workspaces.iter().find(|workspace| workspace.id == id)
    }

    /// Whether `workspace` is the one with focus.
    pub fn is_focused(&self, workspace: &Workspace) -> bool {
        self.focused_workspace
            .as_ref()
            .is_some_and(|focused| focused.id == workspace.id)
    }

    /// The windows on screen in the workspace `id`.
    pub fn windows_on(&self, id: i64) -> impl Iterator<Item = &Client> + '_ {
        self.clients
            .iter()
            .filter(move |client| client.is_on_screen() && client.workspace.id == id)
    }

    /// Whether a window in the workspace `id` asked for attention.
    pub fn is_urgent(&self, id: i64) -> bool {
        self.windows_on(id).any(|client| client.urgent)
    }
}

const STALE_WORKSPACES: u8 = 1;
const STALE_MONITORS: u8 = 2;
const STALE_WINDOWS: u8 = 4;
const STALE_EVERYTHING: u8 = 8;

/// How a tracker asks the compositor: `hyprctl`'s command in, the whole
/// answer out.
pub type Request<'a> = &'a mut dyn FnMut(&str) -> Result<String, Error>;

/// Keeps a [`State`] current from the compositor's answers and events.
#[derive(Debug, Default)]
pub struct Tracker {
    state: State,
    stale: u8,
    /// The addresses that asked for attention since the focus last moved.
    urgent: HashSet<String>,
}

impl Tracker {
    /// A tracker that knows nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Asks for everything, as on a first connection. The submap is kept:
    /// no request tells it, only the events do.
    pub fn refresh(&mut self, request: Request) -> Result<(), Error> {
        let mut monitors: Vec<Monitor> = json(request, "monitors")?;
        monitors.sort_by_key(|monitor| monitor.id);
        let focused_monitor = monitors.iter().find(|monitor| monitor.focused).cloned();
        let mut workspaces: Vec<Workspace> = json(request, "workspaces")?;
        workspaces.retain(|workspace| !workspace.is_special());
        workspaces.sort_by_key(|workspace| workspace.id);
        let clients = self.mark_urgent(json(request, "clients")?);
        let focused_workspace = json(request, "activeworkspace")?;
        let active_window = active_window(request)?;
        self.state = State {
            workspaces,
            clients,
            monitors,
            focused_workspace: Some(focused_workspace),
            focused_monitor,
            active_window,
            submap: std::mem::take(&mut self.state.submap),
        };
        self.stale = 0;
        Ok(())
    }

    /// Notes what `event` changes; [`Tracker::settle`] asks for what it
    /// made stale.
    pub fn apply(&mut self, event: &Event) {
        match event.name.as_str() {
            name::WORKSPACE_V2 => {
                let id = event.field(0).and_then(|id| id.trim().parse().ok());
                let workspace_name = event.field(1).unwrap_or("").trim();
                if let Some(id) = id {
                    self.focus_workspace(id, workspace_name);
                } else {
                    self.stale |= STALE_EVERYTHING;
                }
            }
            name::WORKSPACE => {
                let workspace_name = event.data.trim();
                let known = self
                    .state
                    .workspaces
                    .iter()
                    .find(|workspace| workspace.name == workspace_name)
                    .map(|workspace| (workspace.id, workspace.name.clone()));
                match known {
                    Some((id, name)) => self.focus_workspace(id, &name),
                    None => self.stale |= STALE_EVERYTHING,
                }
            }
            name::FOCUSED_MON_V2 => {
                let id = event.field(1).and_then(|id| id.trim().parse().ok());
                self.focus_monitor(event.field(0).unwrap_or("").trim(), None, id);
            }
            name::FOCUSED_MON => {
                let workspace_name = event.field(1).map(|name| name.trim());
                self.focus_monitor(event.field(0).unwrap_or("").trim(), workspace_name, None);
            }
            name::ACTIVE_WINDOW => {
                let fields = event.fields_up_to(1);
                let class = fields.first().copied().unwrap_or("");
                let title = fields.get(1).copied().unwrap_or("");
                if class.is_empty() && title.is_empty() {
                    self.state.active_window = None;
                } else {
                    let window = self.state.active_window.get_or_insert_with(Client::default);
                    window.class = class.to_owned();
                    window.title = title.to_owned();
                }
            }
            name::ACTIVE_WINDOW_V2 => {
                let address = event.field(0).unwrap_or("").trim();
                if address.is_empty() || event.address(0) == Some(0) {
                    self.state.active_window = None;
                } else {
                    self.state
                        .active_window
                        .get_or_insert_with(Client::default)
                        .address = address.to_owned();
                }
            }
            name::SUBMAP => self.state.submap = event.data.trim().to_owned(),
            name::CREATE_WORKSPACE
            | name::CREATE_WORKSPACE_V2
            | name::DESTROY_WORKSPACE
            | name::DESTROY_WORKSPACE_V2
            | name::RENAME_WORKSPACE => self.stale |= STALE_WORKSPACES,
            name::MOVE_WORKSPACE | name::MOVE_WORKSPACE_V2 => {
                self.stale |= STALE_WORKSPACES | STALE_MONITORS;
            }
            name::MONITOR_ADDED | name::MONITOR_ADDED_V2 | name::MONITOR_REMOVED => {
                self.stale |= STALE_WORKSPACES | STALE_MONITORS;
            }
            name::OPEN_WINDOW
            | name::CLOSE_WINDOW
            | name::MOVE_WINDOW
            | name::MOVE_WINDOW_V2
            | name::WINDOW_TITLE
            | name::WINDOW_TITLE_V2
            | name::CHANGE_FLOATING_MODE
            | name::FULLSCREEN
            | name::PIN
            | name::TOGGLE_GROUP
            | name::MOVE_INTO_GROUP
            | name::MOVE_OUT_OF_GROUP => self.stale |= STALE_WINDOWS,
            name::URGENT => {
                if let Some(address) = event.field(0).map(str::trim) {
                    self.urgent.insert(address.to_owned());
                }
                self.stale |= STALE_WINDOWS;
            }
            name::CONFIG_RELOADED => self.stale |= STALE_EVERYTHING,
            _ => {}
        }
    }

    /// Asks again for what the events since the last call made stale.
    /// An error means the compositor is gone: start over with
    /// [`Tracker::refresh`].
    pub fn settle(&mut self, request: Request) -> Result<(), Error> {
        if self.stale & STALE_EVERYTHING != 0 {
            return self.refresh(request);
        }
        if self.stale & STALE_MONITORS != 0 {
            let mut monitors: Vec<Monitor> = json(request, "monitors")?;
            monitors.sort_by_key(|monitor| monitor.id);
            let focused_name = self.state.focused_monitor.as_ref().map(|m| m.name.as_str());
            for monitor in &mut monitors {
                if focused_name.is_some_and(|name| name == monitor.name) {
                    monitor.focused = true;
                }
            }
            self.state.focused_monitor = monitors.iter().find(|monitor| monitor.focused).cloned();
            self.state.monitors = monitors;
        }
        if self.stale & STALE_WORKSPACES != 0 {
            let mut workspaces: Vec<Workspace> = json(request, "workspaces")?;
            workspaces.retain(|workspace| !workspace.is_special());
            workspaces.sort_by_key(|workspace| workspace.id);
            let focused = self
                .state
                .focused_workspace
                .as_ref()
                .and_then(|focused| workspaces.iter().find(|w| w.id == focused.id))
                .cloned();
            if let Some(focused) = focused {
                self.state.focused_workspace = Some(focused);
            }
            self.state.workspaces = workspaces;
        }
        if self.stale & STALE_WINDOWS != 0 {
            let clients = self.mark_urgent(json(request, "clients")?);
            self.state.clients = clients;
            self.state.active_window = active_window(request)?;
        }
        self.stale = 0;
        Ok(())
    }

    /// What the tracker knows.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// The focus goes to the workspace `id`: the monitor with focus shows
    /// it, and no window is waiting for attention any more.
    fn focus_workspace(&mut self, id: i64, name: &str) {
        let mut workspace = self
            .state
            .workspaces
            .iter()
            .find(|workspace| workspace.id == id)
            .cloned()
            .unwrap_or_default();
        workspace.id = id;
        workspace.name = name.to_owned();
        if let Some(monitor) = self.focused_monitor_mut() {
            monitor.active_workspace = workspace.clone();
        }
        self.state.focused_workspace = Some(workspace);
        self.urgent.clear();
        self.stale |= STALE_WINDOWS;
    }

    /// The focus goes to the monitor `name`, which shows the workspace
    /// the event names, if it names one.
    fn focus_monitor(
        &mut self,
        name: &str,
        workspace_name: Option<&str>,
        workspace_id: Option<i64>,
    ) {
        for monitor in &mut self.state.monitors {
            monitor.focused = monitor.name == name;
        }
        let shown = self
            .state
            .monitors
            .iter()
            .find(|monitor| monitor.name == name)
            .cloned();
        let by_id = workspace_id.and_then(|id| self.state.workspaces.iter().find(|w| w.id == id));
        let by_name = workspace_name.and_then(|workspace_name| {
            self.state
                .workspaces
                .iter()
                .find(|workspace| workspace.name == workspace_name)
        });
        let workspace = by_id.or(by_name).cloned().or_else(|| {
            shown
                .as_ref()
                .map(|monitor| monitor.active_workspace.clone())
        });
        if let Some(workspace) = workspace {
            if let Some(monitor) = self.focused_monitor_mut() {
                monitor.active_workspace = workspace.clone();
            }
            self.state.focused_workspace = Some(workspace);
        }
        self.state.focused_monitor = shown;
        self.urgent.clear();
        self.stale |= STALE_WINDOWS;
    }

    fn focused_monitor_mut(&mut self) -> Option<&mut Monitor> {
        let name = self
            .state
            .focused_monitor
            .as_ref()
            .map(|monitor| monitor.name.as_str());
        self.state
            .monitors
            .iter_mut()
            .find(|monitor| Some(monitor.name.as_str()) == name)
    }

    /// Marks the windows whose address asked for attention.
    fn mark_urgent(&self, mut clients: Vec<Client>) -> Vec<Client> {
        for client in &mut clients {
            client.urgent = self.urgent.contains(&client.address);
        }
        clients
    }
}

fn json<T: DeserializeOwned>(request: Request, command: &str) -> Result<T, Error> {
    let answer = request(&format!("j/{command}"))?;
    serde_json::from_str(&answer).map_err(|source| Error::BadJson {
        command: command.to_owned(),
        source,
    })
}

/// The window with focus; none when the compositor has none to name
/// (`Invalid`, an empty object).
fn active_window(request: Request) -> Result<Option<Client>, Error> {
    let answer = request("j/activewindow")?;
    let client = match serde_json::from_str::<Client>(&answer) {
        Ok(client) => client,
        Err(_) => return Ok(None),
    };
    Ok((!client.address.is_empty()).then_some(client))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::*;

    pub(crate) const MONITORS: &str = r#"[
        {"id": 0, "name": "eDP-1", "focused": true, "width": 1920, "height": 1080, "scale": 1,
         "activeWorkspace": {"id": 1, "name": "1"}},
        {"id": 1, "name": "DP-1", "focused": false, "width": 3840, "height": 2160, "scale": 1.5,
         "activeWorkspace": {"id": 2, "name": "2"}}
    ]"#;
    pub(crate) const WORKSPACES: &str = r#"[
        {"id": 1, "name": "1", "monitor": "eDP-1", "monitorID": 0, "windows": 1},
        {"id": 2, "name": "2", "monitor": "DP-1", "monitorID": 1, "windows": 0},
        {"id": -99, "name": "special:notes", "type": "special", "monitor": "", "monitorID": -1}
    ]"#;
    pub(crate) const CLIENTS: &str = r#"[
        {"address": "0x1", "mapped": true, "class": "kitty", "title": "one",
         "workspace": {"id": 1, "name": "1"}, "monitor": 0},
        {"address": "0x2", "mapped": true, "class": "firefox", "title": "two",
         "workspace": {"id": 2, "name": "2"}, "monitor": 1},
        {"address": "0x3", "mapped": false, "class": "kitty", "title": "unmapped",
         "workspace": {"id": -1, "name": ""}, "monitor": 0}
    ]"#;
    pub(crate) const ACTIVE_WORKSPACE: &str = r#"{"id": 1, "name": "1", "monitor": "eDP-1"}"#;
    pub(crate) const ACTIVE_WINDOW: &str = r#"{"address": "0x1", "mapped": true, "class": "kitty",
        "title": "one", "workspace": {"id": 1, "name": "1"}, "monitor": 0}"#;

    /// The compositor's answers, and what was asked.
    pub(crate) struct Fake {
        pub(crate) answers: HashMap<String, String>,
        pub(crate) asked: RefCell<Vec<String>>,
    }

    impl Fake {
        pub(crate) fn new() -> Self {
            let answers = [
                ("j/monitors", MONITORS),
                ("j/workspaces", WORKSPACES),
                ("j/clients", CLIENTS),
                ("j/activeworkspace", ACTIVE_WORKSPACE),
                ("j/activewindow", ACTIVE_WINDOW),
            ]
            .into_iter()
            .map(|(command, answer)| (command.to_owned(), answer.to_owned()))
            .collect();
            Self {
                answers,
                asked: RefCell::new(Vec::new()),
            }
        }

        /// A tracker over this compositor, asked for everything once.
        pub(crate) fn tracker(&self) -> Tracker {
            let mut tracker = Tracker::new();
            tracker
                .refresh(&mut |command| self.answer(command))
                .unwrap();
            self.asked.borrow_mut().clear();
            tracker
        }

        pub(crate) fn answer(&self, command: &str) -> Result<String, Error> {
            self.asked.borrow_mut().push(command.to_owned());
            self.answers
                .get(command)
                .cloned()
                .ok_or_else(|| Error::Refused {
                    command: command.to_owned(),
                    reply: "no such command".into(),
                })
        }

        /// Settles `tracker`, with every request going to this compositor;
        /// what it asked for is the answer.
        pub(crate) fn settles(&self, tracker: &mut Tracker) -> Vec<String> {
            self.asked.borrow_mut().clear();
            tracker.settle(&mut |command| self.answer(command)).unwrap();
            self.asked.borrow().clone()
        }

        fn apply_all(&self, tracker: &mut Tracker, lines: &[&str]) {
            for line in lines {
                tracker.apply(&Event::parse(line).unwrap());
            }
        }
    }

    #[test]
    fn a_refresh_asks_for_everything_once() {
        let fake = Fake::new();
        let mut tracker = Tracker::new();
        assert_eq!(tracker.state(), &State::default());
        tracker
            .refresh(&mut |command| fake.answer(command))
            .unwrap();
        assert_eq!(
            fake.asked.borrow().as_slice(),
            [
                "j/monitors",
                "j/workspaces",
                "j/clients",
                "j/activeworkspace",
                "j/activewindow"
            ]
        );
        let state = tracker.state();
        assert_eq!(
            state.workspaces.iter().map(|w| w.id).collect::<Vec<_>>(),
            [1, 2]
        );
        assert_eq!(state.monitors.len(), 2);
        assert_eq!(
            state.focused_monitor.as_ref().map(|m| m.name.as_str()),
            Some("eDP-1")
        );
        assert_eq!(state.focused_workspace.as_ref().map(|w| w.id), Some(1));
        assert_eq!(
            state.active_window.as_ref().map(|w| w.title.as_str()),
            Some("one")
        );
        assert_eq!(state.windows_on(1).count(), 1);
        assert_eq!(state.windows_on(2).count(), 1);
        assert!(state.workspace(1).is_some_and(|w| state.is_focused(w)));
        assert_eq!(tracker.state().submap, "");
    }

    #[test]
    fn focus_events_change_the_focus_and_ask_for_the_windows() {
        let fake = Fake::new();
        let mut tracker = fake.tracker();
        fake.apply_all(
            &mut tracker,
            &[
                "workspacev2>>2,2",
                "focusedmonv2>>DP-1,2",
                "activewindowv2>>0x2",
                "activewindow>>firefox,two, with a comma",
                "submap>>resize",
            ],
        );
        let state = tracker.state();
        assert_eq!(state.focused_workspace.as_ref().map(|w| w.id), Some(2));
        assert_eq!(
            state.focused_monitor.as_ref().map(|m| m.name.as_str()),
            Some("DP-1")
        );
        assert!(state.focused_monitor.as_ref().is_some_and(|m| m.focused));
        assert!(!state.monitors[0].focused);
        assert_eq!(
            state.active_window.as_ref().map(|w| w.address.as_str()),
            Some("0x2")
        );
        assert_eq!(
            state.active_window.as_ref().map(|w| w.title.as_str()),
            Some("two, with a comma")
        );
        assert_eq!(state.submap, "resize");
        assert_eq!(fake.settles(&mut tracker), ["j/clients", "j/activewindow"]);

        fake.apply_all(
            &mut tracker,
            &["activewindowv2>>0x0", "activewindow>>,", "submap>>"],
        );
        assert_eq!(tracker.state().active_window, None);
        assert_eq!(tracker.state().submap, "");

        fake.apply_all(&mut tracker, &["focusedmon>>eDP-1,1"]);
        assert_eq!(
            tracker.state().focused_workspace.as_ref().map(|w| w.id),
            Some(1)
        );
        assert_eq!(
            tracker
                .state()
                .focused_monitor
                .as_ref()
                .map(|m| m.name.as_str()),
            Some("eDP-1")
        );

        // A workspace the list does not hold yet is still the focused one.
        fake.apply_all(&mut tracker, &["workspacev2>>5,5"]);
        assert_eq!(
            tracker.state().focused_workspace.as_ref().map(|w| w.id),
            Some(5)
        );
        assert_eq!(tracker.state().monitors[0].active_workspace.id, 5);
    }

    #[test]
    fn structural_events_ask_for_the_stale_lists_once() {
        let fake = Fake::new();
        let mut tracker = fake.tracker();
        fake.apply_all(
            &mut tracker,
            &[
                "createworkspacev2>>3,3",
                "openwindow>>0x9,3,kitty,hi",
                "windowtitlev2>>0x9,bye",
                "moveworkspacev2>>3,3,DP-1",
            ],
        );
        assert_eq!(
            fake.settles(&mut tracker),
            ["j/monitors", "j/workspaces", "j/clients", "j/activewindow"]
        );
        fake.apply_all(&mut tracker, &["monitoradded>>HDMI-A-1"]);
        assert_eq!(fake.settles(&mut tracker), ["j/monitors", "j/workspaces"]);
        fake.apply_all(
            &mut tracker,
            &[
                "activespecial>>special:notes,eDP-1",
                "activelayout>>at-translated-set-2-keyboard,us",
                "screencast>>1,0",
                "whatever>>a,new,event",
            ],
        );
        assert!(fake.settles(&mut tracker).is_empty());
        fake.apply_all(&mut tracker, &["configreloaded>>"]);
        assert_eq!(
            fake.settles(&mut tracker),
            [
                "j/monitors",
                "j/workspaces",
                "j/clients",
                "j/activeworkspace",
                "j/activewindow"
            ]
        );
    }

    #[test]
    fn a_legacy_workspace_event_finds_it_by_name_or_asks() {
        let fake = Fake::new();
        let mut tracker = fake.tracker();
        fake.apply_all(&mut tracker, &["workspace>>2"]);
        assert_eq!(
            tracker.state().focused_workspace.as_ref().map(|w| w.id),
            Some(2)
        );
        assert_eq!(fake.settles(&mut tracker), ["j/clients", "j/activewindow"]);
        fake.apply_all(&mut tracker, &["workspace>>9"]);
        assert_eq!(
            fake.settles(&mut tracker),
            [
                "j/monitors",
                "j/workspaces",
                "j/clients",
                "j/activeworkspace",
                "j/activewindow"
            ]
        );
        assert_eq!(
            tracker.state().focused_workspace.as_ref().map(|w| w.id),
            Some(1)
        );
    }

    #[test]
    fn urgent_lasts_until_the_focus_moves() {
        let mut fake = Fake::new();
        fake.answers.insert(
            "j/clients".into(),
            r#"[{"address": "0x2", "mapped": true, "class": "firefox", "title": "two", "workspace": {"id": 2, "name": "2"}}]"#.into(),
        );
        let mut tracker = fake.tracker();
        assert!(!tracker.state().is_urgent(2));
        fake.apply_all(&mut tracker, &["urgent>>0x2"]);
        fake.settles(&mut tracker);
        assert!(tracker.state().is_urgent(2));
        fake.apply_all(&mut tracker, &["openwindow>>0x4,2,kitty,x"]);
        fake.settles(&mut tracker);
        assert!(tracker.state().is_urgent(2), "asking again keeps it");
        fake.apply_all(&mut tracker, &["workspacev2>>2,2"]);
        fake.settles(&mut tracker);
        assert!(!tracker.state().is_urgent(2), "the focus came to it");
    }

    #[test]
    fn a_compositor_that_cannot_answer_is_an_error() {
        let mut fake = Fake::new();
        fake.answers.remove("j/activewindow");
        let error = Tracker::new()
            .refresh(&mut |command| fake.answer(command))
            .unwrap_err();
        assert_eq!(error.code(), "refused");
        fake.answers.insert("j/activewindow".into(), "{}".into());
        let mut tracker = fake.tracker();
        assert_eq!(tracker.state().active_window, None);
        fake.answers
            .insert("j/workspaces".into(), "not json".into());
        fake.apply_all(&mut tracker, &["createworkspace>>4"]);
        let error = tracker
            .settle(&mut |command| fake.answer(command))
            .unwrap_err();
        assert_eq!(error.code(), "bad-json");
        assert!(error.to_string().contains("workspaces"));
    }

    #[test]
    fn a_window_without_an_answer_ends_the_focus() {
        let mut fake = Fake::new();
        fake.answers
            .insert("j/activewindow".into(), "Invalid".into());
        let tracker = fake.tracker();
        assert_eq!(tracker.state().active_window, None);
    }
}
