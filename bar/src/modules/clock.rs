//! The clock, in the machine's time zone, and the way to hide the strip.

use std::time::Duration;

use nsh_core::{element::AnyElement, prelude::*};

use super::ui::{self, bar_button, theme};

/// The right end of the strip.
pub(crate) fn right(hide: impl Fn() + 'static) -> AnyElement {
    let now = signal(clock());
    set_interval(Duration::from_secs(1), move || now.set(clock()));
    view()
        .flex_row()
        .items_center()
        .h_full()
        .child(ui::text::separator())
        .child(
            text(now)
                .text_size(px(theme::TEXT))
                .number_of_lines(1)
                .tabular_nums()
                .text_color(theme::colors::TEXT)
                .px(px(10.0)),
        )
        .child(
            bar_button()
                .accessibility_label("Hide the bar")
                .on_press(hide)
                .child(ui::text::label("▾", theme::colors::MUTED)),
        )
        .into_element()
}

/// Now, as the strip shows it.
fn clock() -> SharedString {
    chrono::Local::now().format("%H:%M:%S").to_string().into()
}
