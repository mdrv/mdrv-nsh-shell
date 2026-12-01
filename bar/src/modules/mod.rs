//! What the strip shows: a group at each end and the active window
//! between them.

mod active_window;
mod clock;
mod workspaces;

use nsh_core::{element::AnyElement, prelude::*};
use nsh_hyprland::Hyprland;

use super::ui;

/// The strip's left end: the workspaces of the bar's monitor, as the
/// compositor reports them (nothing off Hyprland, or on a screen the
/// compositor does not name).
pub(crate) fn left(hypr: Option<Hyprland>, monitor: Option<SharedString>) -> AnyElement {
    let mut row = view().flex_row().items_center().h_full();
    if let (Some(hypr), Some(monitor)) = (hypr, monitor) {
        row = row.child(workspaces::workspaces(hypr, monitor));
    }
    row.into_element()
}

/// The active window's title, centered on the screen.
pub(crate) fn center(hypr: Option<Hyprland>) -> AnyElement {
    active_window::center(hypr)
}

/// The strip's right end: the clock and the way to hide the strip.
pub(crate) fn right(hide: impl Fn() + 'static) -> AnyElement {
    clock::right(hide)
}
