//! What the request socket answers: workspaces, windows and monitors.
//!
//! Hyprland's JSON grows with its releases, so these types take what a
//! shell needs and default the rest: an answer without a field still
//! decodes, one with a field of another type does not
//! ([`crate::Error::BadJson`]). The fields follow Hyprland 0.57.

use serde::{Deserialize, Serialize};

/// A workspace, as `j/workspaces` lists them and as windows and monitors
/// name them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct Workspace {
    /// Its id; a special workspace's is negative.
    pub id: i64,
    /// Its name, `special:…` for a special workspace.
    pub name: String,
    /// The monitor showing it.
    pub monitor: String,
    /// That monitor's id.
    #[serde(rename = "monitorID")]
    pub monitor_id: i64,
    /// The windows in it, on screen or not.
    pub windows: usize,
    /// Whether one of them is fullscreen.
    #[serde(rename = "hasfullscreen")]
    pub has_fullscreen: bool,
    /// Whether the compositor keeps it once it is empty.
    #[serde(rename = "ispersistent")]
    pub is_persistent: bool,
    /// The address of the window that last had focus in it.
    #[serde(rename = "lastwindow")]
    pub last_window: String,
    /// That window's title.
    #[serde(rename = "lastwindowtitle")]
    pub last_window_title: String,
    /// Its kind: `normal` or `special`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Its layout: `dwindle` or `master`.
    #[serde(rename = "tiledLayout")]
    pub tiled_layout: Option<String>,
}

impl Workspace {
    /// Whether it is a special (scratchpad) workspace.
    pub fn is_special(&self) -> bool {
        self.kind == "special" || self.name.starts_with("special:")
    }
}

/// A monitor, as `j/monitors` lists them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct Monitor {
    /// Its id.
    pub id: i64,
    /// Its name, as the configuration names it (`eDP-1`).
    pub name: String,
    /// What it is, as the display reports it.
    pub description: String,
    /// Its maker.
    pub make: String,
    /// Its model.
    pub model: String,
    /// Its serial number.
    pub serial: String,
    /// Its mode's width in pixels.
    pub width: i64,
    /// Its mode's height in pixels.
    pub height: i64,
    /// Its position among the other monitors, in logical pixels.
    pub x: i64,
    /// See [`Monitor::x`].
    pub y: i64,
    /// Its panel's width in millimetres, as reported.
    pub physical_width: i64,
    /// Its panel's height in millimetres, as reported.
    pub physical_height: i64,
    /// Its scale.
    pub scale: f64,
    /// Its rotation in 90° steps, 0 to 7; 4 and up are flipped as well.
    pub transform: i64,
    /// Its refresh rate in Hz.
    #[serde(rename = "refreshRate")]
    pub refresh_rate: f64,
    /// Whether it is the one with focus.
    pub focused: bool,
    /// Whether its pixels are on (`dpmsStatus` in the answer).
    #[serde(rename = "dpmsStatus")]
    pub dpms_status: bool,
    /// Whether the configuration disabled it.
    pub disabled: bool,
    /// Whether variable refresh rate is on.
    pub vrr: bool,
    /// The space kept free around it: top, bottom, left and right, in
    /// logical pixels (as `hyprctl monitors` lists them).
    pub reserved: Vec<i64>,
    /// The workspace it shows.
    #[serde(rename = "activeWorkspace")]
    pub active_workspace: Workspace,
    /// The special workspace it shows, if any.
    #[serde(
        default,
        rename = "specialWorkspace",
        deserialize_with = "a_special_workspace"
    )]
    pub special_workspace: Option<Workspace>,
    /// The modes it can be set to (`1920x1080@60Hz`).
    #[serde(rename = "availableModes")]
    pub available_modes: Vec<String>,
    /// The monitor it mirrors, or `none`.
    #[serde(rename = "mirrorOf")]
    pub mirror_of: String,
    /// Its format (`XRGB8888`).
    #[serde(rename = "currentFormat")]
    pub current_format: String,
}

impl Monitor {
    /// Its size in logical pixels: the mode's, divided by the scale and
    /// rounded as the compositor does.
    pub fn logical_size(&self) -> (i64, i64) {
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        (
            (self.width as f64 / scale).round() as i64,
            (self.height as f64 / scale).round() as i64,
        )
    }
}

/// The compositor answers a special workspace with every field empty
/// when the monitor shows none: that is no workspace.
fn a_special_workspace<'de, D>(deserializer: D) -> Result<Option<Workspace>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<Workspace>::deserialize(deserializer)?
        .filter(|workspace| !workspace.name.is_empty()))
}

/// A window, as `j/clients` lists them and `j/activewindow` names one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct Client {
    /// Its address (`0x…`), its identity in events.
    pub address: String,
    /// Whether the compositor shows it.
    pub mapped: bool,
    /// Whether it is hidden (a minimized window, one of a group's).
    pub hidden: bool,
    /// Whether it floats.
    pub floating: bool,
    /// 0 when neither maximized nor fullscreen, 1 maximized, 2 fullscreen.
    pub fullscreen: i64,
    /// The same, as the window itself asked for it (`fullscreenClient`).
    #[serde(rename = "fullscreenClient")]
    pub fullscreen_client: i64,
    /// Whether it is pinned, shown on every workspace.
    pub pinned: bool,
    /// Whether it is an Xwayland window.
    pub xwayland: bool,
    /// Its app's class (`kitty`).
    pub class: String,
    /// The class it started with.
    #[serde(rename = "initialClass")]
    pub initial_class: String,
    /// Its title.
    pub title: String,
    /// The title it started with.
    #[serde(rename = "initialTitle")]
    pub initial_title: String,
    /// Its process.
    pub pid: i64,
    /// The id of the monitor showing it.
    pub monitor: i64,
    /// The workspace it is in.
    pub workspace: Workspace,
    /// Its position, `x` then `y`.
    pub at: Vec<i64>,
    /// Its size, width then height.
    pub size: Vec<i64>,
    /// The addresses of the windows grouped with it.
    pub grouped: Vec<String>,
    /// Its tags.
    pub tags: Vec<String>,
    /// The id its app gives it, if any.
    #[serde(rename = "stableId")]
    pub stable_id: Option<String>,
    /// How its app describes it, if it does.
    #[serde(rename = "xdgDescription")]
    pub xdg_description: Option<String>,
    /// Its app's tag for it, if any.
    #[serde(rename = "xdgTag")]
    pub xdg_tag: Option<String>,
    /// Whether it asked for attention since it last had it. The answer
    /// has no such field: the tracker sets it from the `urgent` event.
    pub urgent: bool,
    /// Its place in the compositor's focus history: `0` is the window
    /// with focus, `1` the one that had it before. A compositor too old
    /// to keep the history answers without the field.
    #[serde(rename = "focusHistoryID")]
    pub focus_history_id: Option<i64>,
}

impl Client {
    /// Whether the compositor shows it on a workspace.
    pub fn is_on_screen(&self) -> bool {
        self.mapped && !self.hidden
    }

    /// Whether it is maximized or fullscreen.
    pub fn is_fullscreen(&self) -> bool {
        self.fullscreen > 0 || self.fullscreen_client > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORKSPACE: &str = r#"{
        "address": "1", "id": 1, "type": "normal", "name": "1", "monitor": "eDP-1",
        "monitorID": 0, "windows": 1, "hasfullscreen": false, "lastwindow": "0x5604aa59eec0",
        "lastwindowtitle": "a title, with a comma", "ispersistent": false, "tiledLayout": "dwindle"
    }"#;

    const MONITOR: &str = r#"{
        "id": 0, "name": "eDP-1", "description": "AU Optronics 0x222D", "make": "AU Optronics",
        "model": "0x222D", "serial": "", "width": 1920, "height": 1080, "physicalWidth": 290,
        "physicalHeight": 170, "refreshRate": 60.049, "x": 32, "y": 0,
        "activeWorkspace": { "address": "1", "id": 1, "type": "normal", "name": "1" },
        "specialWorkspace": { "address": "", "type": "", "name": "" },
        "reserved": [0, 0, 0, 0], "scale": 1, "transform": 0, "focused": true,
        "dpmsStatus": true, "vrr": false, "solitary": "0", "solitaryBlockedBy": ["WINDOWED"],
        "activelyTearing": false, "disabled": false, "currentFormat": "XRGB8888",
        "mirrorOf": "none", "availableModes": ["1920x1080@60.05Hz"], "colorManagementPreset": "srgb",
        "sdrBrightness": 1, "hardwareCursorsInUse": false, "hardwareDetails": { "backend": "drm" }
    }"#;

    const CLIENT: &str = r#"{
        "address": "0x5604aa59eec0", "mapped": true, "hidden": false, "acceptsInput": true,
        "at": [40, 40], "size": [1840, 1000], "workspace": { "address": "1", "id": 1, "name": "1" },
        "floating": false, "monitor": 0, "class": "kitty", "title": "a title",
        "initialClass": "kitty", "initialTitle": "kitty", "pid": 23164, "xwayland": false,
        "pinned": false, "fullscreen": 0, "fullscreenClient": 0, "grouped": [], "tags": [],
        "focusHistoryID": 0
    }"#;

    #[test]
    fn the_answers_of_057_decode() {
        let workspace: Workspace = serde_json::from_str(WORKSPACE).unwrap();
        assert_eq!((workspace.id, workspace.name.as_str()), (1, "1"));
        assert_eq!(workspace.monitor_id, 0);
        assert!(!workspace.is_special());
        assert!(
            Workspace {
                kind: "special".into(),
                name: "special:notes".into(),
                id: -99,
                ..Default::default()
            }
            .is_special()
        );

        let monitor: Monitor = serde_json::from_str(MONITOR).unwrap();
        assert_eq!(monitor.logical_size(), (1920, 1080));
        assert_eq!(monitor.active_workspace.id, 1);
        assert!(monitor.special_workspace.is_none());
        assert!(monitor.focused && monitor.dpms_status);
        let scaled = Monitor {
            width: 2560,
            height: 1600,
            scale: 2.0,
            special_workspace: Some(Workspace {
                name: "special:notes".into(),
                ..Default::default()
            }),
            ..monitor.clone()
        };
        assert_eq!(scaled.logical_size(), (1280, 800));
        assert_eq!(
            scaled.special_workspace,
            Some(Workspace {
                name: "special:notes".into(),
                ..Default::default()
            })
        );

        let client: Client = serde_json::from_str(CLIENT).unwrap();
        assert!(client.is_on_screen() && !client.is_fullscreen());
        assert_eq!((client.workspace.id, client.class.as_str()), (1, "kitty"));
        assert!(
            !Client {
                hidden: true,
                mapped: true,
                ..client.clone()
            }
            .is_on_screen()
        );
        assert!(
            Client {
                fullscreen_client: 1,
                ..client
            }
            .is_fullscreen()
        );
    }

    #[test]
    fn a_shorter_answer_decodes_too() {
        let workspace: Workspace = serde_json::from_str(r#"{"id": 3, "name": "3"}"#).unwrap();
        assert_eq!(
            workspace,
            Workspace {
                id: 3,
                name: "3".into(),
                ..Default::default()
            }
        );
        let window: Client = serde_json::from_str("{}").unwrap();
        assert_eq!(window, Client::default());
        let monitor: Monitor = serde_json::from_str(
            r#"{"id": 1, "name": "DP-1", "width": 3840, "height": 2160, "scale": 1.5}"#,
        )
        .unwrap();
        assert_eq!(monitor.logical_size(), (2560, 1440));
        assert!(monitor.reserved.is_empty());
    }
}
