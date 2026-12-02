//! Text in the strip.

use nsh_core::{
    element::{AdaptiveColor, AnyElement, SharedString},
    prelude::*,
};

use super::theme;

/// One line of the strip's text, in `color`.
pub(crate) fn label(
    content: impl IntoReactive<SharedString>,
    color: impl IntoReactive<AdaptiveColor>,
) -> AnyElement {
    text(content)
        .font_family(theme::FONT)
        .text_size(px(theme::TEXT))
        .number_of_lines(1)
        .text_color(color)
        .into_element()
}

/// One line of the strip's text, ending in an ellipsis where it is cut.
pub(crate) fn ellipsis(
    content: impl IntoReactive<SharedString>,
    color: impl IntoReactive<AdaptiveColor>,
) -> AnyElement {
    text(content)
        .font_family(theme::FONT)
        .text_size(px(theme::TEXT))
        .number_of_lines(1)
        .truncate()
        .text_color(color)
        .into_element()
}

/// A hairline between groups: upright in the strip, flat in a strip along
/// a vertical edge (`vertical`).
pub(crate) fn separator(vertical: bool) -> AnyElement {
    let (width, height) = if vertical {
        (theme::HEIGHT - 16.0, theme::SEPARATOR)
    } else {
        (theme::SEPARATOR, theme::HEIGHT - 16.0)
    };
    view()
        .w(px(width))
        .h(px(height))
        .bg(theme::colors::SEPARATOR)
        .into_element()
}
