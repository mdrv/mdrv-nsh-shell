//! What the strip shows: a group at each end and the active window
//! between them.

mod active_window;
mod battery;
mod clock;
pub(crate) mod keyboard;
mod media;
mod tray;
mod workspaces;

use nsh_core::{element::AnyElement, prelude::*};
use nsh_hyprland::Hyprland;
use nsh_mpris::Mpris;
use nsh_osk::Osk;
use nsh_tray::Tray;
use nsh_upower::Upower;

use tray::{Menus, Open};

use super::ui;

/// The strip's left end: the workspaces of the bar's monitor, as the
/// compositor reports them (nothing off Hyprland, or on a screen the
/// compositor does not name), then the active player's track.
pub(crate) fn left(
    hypr: Option<Hyprland>,
    monitor: Option<SharedString>,
    mpris: Option<Mpris>,
) -> AnyElement {
    let mut row = view().flex_row().items_center().h_full();
    if let (Some(hypr), Some(monitor)) = (&hypr, &monitor) {
        row = row.child(workspaces::workspaces(hypr.clone(), monitor.clone()));
    }
    if let Some(mpris) = mpris {
        row = row.child(ui::text::separator()).child(media::media(mpris));
    }
    row.into_element()
}

/// The active window's title, centered on the screen.
pub(crate) fn center(hypr: Option<Hyprland>) -> AnyElement {
    active_window::center(hypr)
}

/// The strip's right end: the tray's items, the battery, the clock, the
/// keyboard, and the way to hide the strip.
pub(crate) fn right(
    hide: impl Fn() + 'static,
    upower: Option<Upower>,
    tray: Option<TrayPart>,
    osk: Option<Osk>,
) -> AnyElement {
    clock::right(hide, upower, tray, osk)
}

/// The tray's items of one screen, and the menus they open.
#[derive(Debug, Clone)]
pub(crate) struct TrayPart {
    /// The tray.
    pub tray: Tray,
    /// The open menu.
    pub menus: Menus,
    /// The screen (`desktop_el::displays()`'s index).
    pub display: usize,
    /// The screen's width in points.
    pub width: f32,
}

/// The menu window of screen `index` (see [`tray::menu_window`]).
pub(crate) fn menu_window(
    tray: Tray,
    menus: Menus,
    display: &nsh_core::desktop::Display,
    index: usize,
) -> AnyElement {
    tray::menu_window(tray, menus, display, index)
}

/// Opens the menu of the tray's first item that has one, on the first
/// screen at its left, or closes the open one: a command from outside
/// (`mdrv-bar menu`) toggles it.
pub(crate) fn first_menu(tray: &Tray, menus: Menus) {
    if menus.get_untracked().is_some() {
        menus.set(None);
        return;
    }
    if let Some(item) = tray
        .items()
        .get_untracked()
        .into_iter()
        .find(|item| item.menu.is_some())
    {
        tray::open_menu(tray, &item, menus, 0, f32::MAX, 16.0);
    }
}

/// The state of the menus: no menu is open.
pub(crate) fn menus() -> Menus {
    signal(None::<Open>)
}
