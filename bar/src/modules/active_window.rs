//! The active window's title, centered on the screen whatever the groups
//! at the ends weigh: it takes the middle half and no touch.

use nsh_core::{
    element::{AnyElement, SharedString, percentage},
    prelude::*,
};
use nsh_hyprland::Hyprland;

use super::ui::{self, theme};

/// The active window's title (its class when it has none).
pub(crate) fn center(hypr: Option<Hyprland>) -> AnyElement {
    let title = hypr.map(|hypr| {
        computed(move || {
            hypr.active_window().with(|window| {
                window
                    .as_ref()
                    .filter(|window| window.mapped)
                    .map(|window| {
                        SharedString::from(if window.title.is_empty() {
                            window.class.clone()
                        } else {
                            window.title.clone()
                        })
                    })
                    .unwrap_or_default()
            })
        })
    });
    view()
        .absolute()
        .top(px(0.0))
        .bottom(px(0.0))
        .left(percentage(25.0))
        .w(percentage(50.0))
        .flex_row()
        .items_center()
        .justify_center()
        .pointer_events(PointerEvents::None)
        .child(match title {
            Some(title) => ui::text::ellipsis(title, theme::colors::MUTED),
            None => ui::text::ellipsis(SharedString::from(""), theme::colors::MUTED),
        })
        .into_element()
}
