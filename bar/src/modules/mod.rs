//! What the strip shows: a group at each end and the active window
//! between them.

mod active_window;
mod battery;
mod clock;
mod control;
mod emoji;
pub(crate) mod keyboard;
mod media;
mod system;

pub(crate) use clock::Showing;
pub(crate) use control::window as control_window;
pub(crate) use emoji::recent_load;
pub(crate) use tray::menu_layer;
pub(crate) use workspaces::Showing as WsShowing;
mod tray;
mod workspaces;

use nsh_core::{
    element::{AnyElement, ElementRef},
    prelude::*,
};
use nsh_hyprland::Hyprland;
use nsh_mpris::Mpris;
use nsh_osk::Osk;
use nsh_tray::Tray;
use nsh_upower::Upower;
use tray::{Menus, Open};

use super::{config::Part, shell::Side, ui};
use crate::ui::theme::Palette;

/// The strip's left end (its top, along a vertical edge): the modules the
/// settings list before the active window's title, in their order — the
/// workspaces of the bar's monitor, then the active player's track. A
/// module whose service is away, or that has no room along a vertical
/// edge, is not shown; a separator stands between whatever two are.
pub(crate) fn left(
    parts: &[Part],
    hypr: Option<Hyprland>,
    monitor: Option<SharedString>,
    mpris: Option<Mpris>,
    vertical: bool,
    ws_showing: WsShowing,
    on_screen: usize,
    palette: &Palette,
) -> AnyElement {
    let mut group = if vertical {
        view().flex_col().items_center().w_full()
    } else {
        view().flex_row().items_center().h_full()
    };
    let mut placed = 0;
    for part in parts {
        let shown = match part {
            Part::Workspaces => match (&hypr, &monitor) {
                (Some(hypr), Some(monitor)) => Some(workspaces::workspaces(
                    hypr.clone(),
                    monitor.clone(),
                    vertical,
                    ws_showing,
                    on_screen,
                    palette,
                )),
                _ => None,
            },
            Part::Media if !vertical => mpris.clone().map(|mpris| media::media(mpris, palette)),
            // The title and what follows it belong to the other groups.
            Part::ActiveWindow => break,
            _ => None,
        };
        let Some(shown) = shown else { continue };
        group = if placed == 0 {
            group.child(shown)
        } else {
            group
                .child(ui::text::separator(vertical, *palette))
                .child(shown)
        };
        placed += 1;
    }
    group.into_element()
}

/// The active window's title, centered on the screen: along a horizontal
/// edge only, as the title has no room along a vertical one, and only
/// when the settings list it.
pub(crate) fn center(
    parts: &[Part],
    hypr: Option<Hyprland>,
    vertical: bool,
    palette: &Palette,
) -> Option<AnyElement> {
    (!vertical && parts.contains(&Part::ActiveWindow)).then(|| active_window::center(hypr, palette))
}

/// The strip's right end (its bottom, along a vertical edge): the modules
/// the settings list after the active window's title, in their order,
/// then the ways to the emoji, the controls and out of view. Hovering the
/// clock shows the date (`on_screen` is this screen's index in
/// `showing`'s pairs), pressing it the calendar.
pub(crate) fn right(
    parts: &[Part],
    hide: impl Fn() + 'static,
    upower: Option<Upower>,
    tray: Option<TrayPart>,
    osk: Option<Osk>,
    vertical: bool,
    side: Side,
    on_screen: usize,
    showing: clock::Showing,
    emoji: Signal<Option<usize>>,
    control: Signal<Option<usize>>,
    clock: ElementRef,
    palette: &Palette,
) -> AnyElement {
    clock::right(
        parts, hide, upower, tray, osk, vertical, side, on_screen, showing, emoji, control, clock,
        palette,
    )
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

/// The menu window of screen `index` (see [`tray::menu_window`]), its
/// panel beside the strip on `side`.
pub(crate) fn menu_window(
    tray: Tray,
    menus: Menus,
    display: &nsh_core::desktop::Display,
    index: usize,
    side: Signal<Side>,
    palette: &Palette,
) -> AnyElement {
    tray::menu_window(tray, menus, display, index, side, palette)
}

/// The clock's popup window of screen `index` (see [`clock::popup_window`]),
/// its panel beside the strip on `side`.
pub(crate) fn clock_popup_window(
    showing: clock::Showing,
    display: &nsh_core::desktop::Display,
    index: usize,
    side: Signal<Side>,
    locale: Signal<crate::config::Locale>,
    clock: ElementRef,
    palette: &Palette,
) -> Vec<AnyElement> {
    vec![
        clock::preview_window(
            showing,
            display,
            index,
            side,
            locale,
            clock.clone(),
            palette,
        ),
        clock::calendar_window(
            showing,
            display,
            index,
            side,
            locale,
            signal(0),
            clock,
            palette,
        ),
    ]
}

/// The card of the screen's hovered workspace: the windows it holds,
/// a press focusing one.
pub(crate) fn workspaces_popup_window(
    showing: WsShowing,
    hypr: Option<Hyprland>,
    display: &nsh_core::desktop::Display,
    index: usize,
    side: Signal<Side>,
    palette: &Palette,
) -> AnyElement {
    let hypr = hypr.expect("the workspace's card needs the compositor");
    workspaces::popup_window(showing, hypr, display, index, side, palette)
}

/// The emoji picker's window over `display`: the app's button opens it,
/// the strip's edge and the locale shape it, a pick types through the
/// keyboard's wire.
pub(crate) fn emoji_picker_window(
    shown: Signal<Option<usize>>,
    osk: Option<Osk>,
    display: &nsh_core::desktop::Display,
    index: usize,
    side: Signal<Side>,
    locale: Signal<crate::config::Locale>,
    recent: Signal<Vec<SharedString>>,
    palette: &Palette,
) -> AnyElement {
    let osk = osk.expect("the emoji picker needs the keyboard");
    emoji::picker_window(shown, osk, display, index, side, locale, recent, palette)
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
