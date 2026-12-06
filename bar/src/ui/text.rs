//! Text in the strip.

use nsh_core::{
    element::{AdaptiveColor, AnyElement, SharedString},
    prelude::*,
};

use super::{theme, theme::Palette};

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

/// One icon glyph of the strip's buttons. A glyph's ink runs wider
/// than the width its advance measures, and the painter cuts the
/// overflow: the box takes a width of its own so the ink fits, and
/// the line centers in it.
pub(crate) fn icon(
    content: impl IntoReactive<SharedString>,
    color: impl IntoReactive<AdaptiveColor>,
) -> AnyElement {
    text(content)
        .font_family(theme::FONT)
        .text_size(px(theme::TEXT))
        .number_of_lines(1)
        .min_w(px(20.0))
        .text_center()
        .text_color(color)
        .into_element()
}

/// The bubble a hover reads: an icon-only button's name, as a
/// tooltip's content (`.tooltip(ui::text::tip("Reboot"))`).
pub(crate) fn tip(label: &'static str, colors: Palette) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(theme::RADIUS))
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
        .child(
            text(label)
                .font_family(theme::FONT)
                .text_size(px(theme::TEXT))
                .number_of_lines(1)
                .text_color(colors.text),
        )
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
        // A flex child keeps its content's width unless told it may
        // shrink: without this the truncation never sees a box to
        // truncate in.
        .min_w(px(0.0))
        .truncate()
        .text_color(color)
        .into_element()
}

/// One line of the strip's text, centered in its row, ending in an
/// ellipsis where the row cuts it: a max of the row's width is the box
/// the truncation cuts at (`ellipsis` alone still measures its content
/// and spills over the strip).
pub(crate) fn centered_ellipsis(
    content: impl IntoReactive<SharedString>,
    color: impl IntoReactive<AdaptiveColor>,
) -> AnyElement {
    text(content)
        .font_family(theme::FONT)
        .text_size(px(theme::TEXT))
        .number_of_lines(1)
        // The treemap label's clamp: a max of the parent's width is what
        // finally tells the text's box a size to hold and cut at.
        .max_w(relative(1.0))
        .truncate()
        .text_center()
        .text_color(color)
        .into_element()
}

/// A hairline between groups: upright in the strip, flat in a strip along
/// a vertical edge (`vertical`).
pub(crate) fn separator(vertical: bool, colors: Palette) -> AnyElement {
    let (width, height) = if vertical {
        (theme::HEIGHT - 16.0, theme::SEPARATOR)
    } else {
        (theme::SEPARATOR, theme::HEIGHT - 16.0)
    };
    view()
        .w(px(width))
        .h(px(height))
        .bg(colors.separator)
        .into_element()
}
