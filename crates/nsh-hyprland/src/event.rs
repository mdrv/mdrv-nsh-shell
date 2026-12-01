//! The compositor's events: one line each, `name>>data`.
//!
//! Hyprland writes an event to every connected client as it happens, as
//! `name>>data\n` (`workspacev2>>2,web`). The data is a few fields
//! separated by commas, except where the last field is free text (a
//! window's title), which may hold commas itself: [`Event::fields_up_to`]
//! keeps it whole. The names and their data are Hyprland's (0.57); the
//! ones ending in `v2` carry a workspace's id where the others carry its
//! name. [`name`] lists them.

use std::fmt;
use std::str::FromStr;

/// The event names Hyprland writes, with what their data holds.
pub mod name {
    /// The focused workspace changed at a user's request (not with the
    /// mouse): `WORKSPACENAME`.
    pub const WORKSPACE: &str = "workspace";
    /// As [`WORKSPACE`]: `WORKSPACEID,WORKSPACENAME`.
    pub const WORKSPACE_V2: &str = "workspacev2";
    /// The focused monitor changed: `MONNAME,WORKSPACENAME`.
    pub const FOCUSED_MON: &str = "focusedmon";
    /// As [`FOCUSED_MON`]: `MONNAME,WORKSPACEID`.
    pub const FOCUSED_MON_V2: &str = "focusedmonv2";
    /// The focused window changed: `WINDOWCLASS,WINDOWTITLE`; both empty
    /// when none is.
    pub const ACTIVE_WINDOW: &str = "activewindow";
    /// The focused window changed: `WINDOWADDRESS` (`0x0` when none is).
    pub const ACTIVE_WINDOW_V2: &str = "activewindowv2";
    /// A window went fullscreen or left it: `0` or `1`.
    pub const FULLSCREEN: &str = "fullscreen";
    /// A monitor was unplugged: `MONNAME`.
    pub const MONITOR_REMOVED: &str = "monitorremoved";
    /// A monitor was plugged in: `MONNAME`.
    pub const MONITOR_ADDED: &str = "monitoradded";
    /// As [`MONITOR_ADDED`]: `MONITORID,MONNAME,MONITORDESCRIPTION`.
    pub const MONITOR_ADDED_V2: &str = "monitoraddedv2";
    /// A workspace was made: `WORKSPACENAME`.
    pub const CREATE_WORKSPACE: &str = "createworkspace";
    /// As [`CREATE_WORKSPACE`]: `WORKSPACEID,WORKSPACENAME`.
    pub const CREATE_WORKSPACE_V2: &str = "createworkspacev2";
    /// A workspace was dropped: `WORKSPACENAME`.
    pub const DESTROY_WORKSPACE: &str = "destroyworkspace";
    /// As [`DESTROY_WORKSPACE`]: `WORKSPACEID,WORKSPACENAME`.
    pub const DESTROY_WORKSPACE_V2: &str = "destroyworkspacev2";
    /// A workspace changed monitor: `WORKSPACENAME,MONNAME`.
    pub const MOVE_WORKSPACE: &str = "moveworkspace";
    /// As [`MOVE_WORKSPACE`]: `WORKSPACEID,WORKSPACENAME,MONNAME`.
    pub const MOVE_WORKSPACE_V2: &str = "moveworkspacev2";
    /// A workspace was renamed: `WORKSPACEID,NEWNAME`.
    pub const RENAME_WORKSPACE: &str = "renameworkspace";
    /// The special workspace shown on a monitor changed (empty name when
    /// it closed): `WORKSPACENAME,MONNAME`.
    pub const ACTIVE_SPECIAL: &str = "activespecial";
    /// The active keyboard's layout changed: `KEYBOARDNAME,LAYOUTNAME`.
    pub const ACTIVE_LAYOUT: &str = "activelayout";
    /// A window opened: `WINDOWADDRESS,WORKSPACENAME,WINDOWCLASS,WINDOWTITLE`.
    pub const OPEN_WINDOW: &str = "openwindow";
    /// A window closed: `WINDOWADDRESS`.
    pub const CLOSE_WINDOW: &str = "closewindow";
    /// A window changed workspace: `WINDOWADDRESS,WORKSPACENAME`.
    pub const MOVE_WINDOW: &str = "movewindow";
    /// As [`MOVE_WINDOW`]: `WINDOWADDRESS,WORKSPACEID,WORKSPACENAME`.
    pub const MOVE_WINDOW_V2: &str = "movewindowv2";
    /// A layer surface was mapped: `NAMESPACE`.
    pub const OPEN_LAYER: &str = "openlayer";
    /// A layer surface was unmapped: `NAMESPACE`.
    pub const CLOSE_LAYER: &str = "closelayer";
    /// The keybind submap changed (the default is empty): `SUBMAPNAME`.
    pub const SUBMAP: &str = "submap";
    /// A window started or stopped floating: `WINDOWADDRESS,0|1`.
    pub const CHANGE_FLOATING_MODE: &str = "changefloatingmode";
    /// A window asked for attention: `WINDOWADDRESS`.
    pub const URGENT: &str = "urgent";
    /// A screencopy client started or stopped: `STATE,OWNER`.
    pub const SCREENCAST: &str = "screencast";
    /// A window's title changed: `WINDOWADDRESS`.
    pub const WINDOW_TITLE: &str = "windowtitle";
    /// A window's title changed: `WINDOWADDRESS,WINDOWTITLE`.
    pub const WINDOW_TITLE_V2: &str = "windowtitlev2";
    /// A window group was made or destroyed: `0|1,WINDOWADDRESS…`.
    pub const TOGGLE_GROUP: &str = "togglegroup";
    /// A window joined a group: `WINDOWADDRESS`.
    pub const MOVE_INTO_GROUP: &str = "moveintogroup";
    /// A window left a group: `WINDOWADDRESS`.
    pub const MOVE_OUT_OF_GROUP: &str = "moveoutofgroup";
    /// The group lock was ignored or respected again: `0|1`.
    pub const IGNORE_GROUP_LOCK: &str = "ignoregrouplock";
    /// Groups were locked or unlocked: `0|1`.
    pub const LOCK_GROUPS: &str = "lockgroups";
    /// The configuration was reloaded: nothing.
    pub const CONFIG_RELOADED: &str = "configreloaded";
    /// A window was pinned or unpinned: `WINDOWADDRESS,0|1`.
    pub const PIN: &str = "pin";
}

/// One line of the event socket.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct Event {
    /// What happened, one of [`name`] or whatever a newer compositor adds.
    pub name: String,
    /// Its fields, comma-separated, as the compositor wrote them.
    pub data: String,
}

impl Event {
    /// The event `name>>data`.
    pub fn new(name: impl Into<String>, data: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            data: data.into(),
        }
    }

    /// The event of a line as the socket writes it (a trailing newline is
    /// fine); `None` for a line with no `>>`.
    pub fn parse(line: &str) -> Option<Self> {
        let line = line.trim_end_matches(['\r', '\n']);
        let (name, data) = line.split_once(">>")?;
        if name.is_empty() {
            return None;
        }
        Some(Self::new(name, data))
    }

    /// The data's fields, split at every comma.
    pub fn fields(&self) -> impl Iterator<Item = &str> {
        self.data.split(',')
    }

    /// The first `head` fields, the rest of the data whole as the last
    /// one: a title keeps its commas.
    pub fn fields_up_to(&self, head: usize) -> Vec<&str> {
        self.data.splitn(head + 1, ',').collect()
    }

    /// Field `index`, or `None` when the data is shorter.
    pub fn field(&self, index: usize) -> Option<&str> {
        self.fields().nth(index)
    }

    /// Field `index` as a window address (`0x…`), or `None`.
    pub fn address(&self, index: usize) -> Option<u64> {
        let field = self.field(index)?;
        let digits = field.trim().trim_start_matches("0x");
        if digits.is_empty() {
            return None;
        }
        u64::from_str_radix(digits, 16).ok()
    }
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}>>{}", self.name, self.data)
    }
}

impl FromStr for Event {
    type Err = ();

    fn from_str(line: &str) -> Result<Self, Self::Err> {
        Event::parse(line).ok_or(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_a_name_and_its_data() {
        let event = Event::parse("workspacev2>>2,web\n").unwrap();
        assert_eq!(event.name, "workspacev2");
        assert_eq!(event.fields().collect::<Vec<_>>(), ["2", "web"]);
        assert_eq!(event.to_string(), "workspacev2>>2,web");
        assert_eq!(
            "submap>>\n".parse::<Event>().unwrap(),
            Event::new("submap", "")
        );
        assert!("noise\n".parse::<Event>().is_err());
        assert!(">>data".parse::<Event>().is_err());
    }

    #[test]
    fn a_title_keeps_its_commas() {
        let event = Event::new("openwindow", "0x55a,3,kitty,Hello, world, again");
        assert_eq!(
            event.fields_up_to(3),
            ["0x55a", "3", "kitty", "Hello, world, again"]
        );
        assert_eq!(event.address(0), Some(0x55a));
        let active = Event::new("activewindow", "kitty,a, b");
        assert_eq!(active.fields_up_to(1), ["kitty", "a, b"]);
        assert_eq!(active.fields().count(), 3);
        assert_eq!(Event::new("activewindowv2", "0x0").address(0), Some(0));
        assert_eq!(Event::new("activewindowv2", "").address(0), None);
    }
}
