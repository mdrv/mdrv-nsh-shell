//! What the strip shows: a group at each end and the active window
//! between them.

mod active_window;
mod battery;
mod clock;
mod media;
mod workspaces;

use nsh_core::{element::AnyElement, prelude::*};
use nsh_hyprland::Hyprland;
use nsh_mpris::Mpris;
use nsh_upower::Upower;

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

/// The strip's right end: the battery, the clock, and the way to hide
/// the strip.
pub(crate) fn right(hide: impl Fn() + 'static, upower: Option<Upower>) -> AnyElement {
    clock::right(hide, upower)
}
