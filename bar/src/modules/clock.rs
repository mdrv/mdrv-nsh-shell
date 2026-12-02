//! The clock, in the machine's time zone, the keyboard, and the way to
//! hide the strip.

use std::time::Duration;

use nsh_core::{element::AnyElement, prelude::*};
use nsh_osk::Osk;
use nsh_upower::Upower;

use super::ui::{self, bar_button, theme};
use super::{Side, TrayPart, battery, keyboard, system, tray};

/// The right end of the strip (its bottom along a vertical edge): the
/// battery (when there is one to show), the machine's memory and the
/// graphics memory (when a card reports any), a hairline, the clock, the
/// keyboard (when there is one), the hide button, which points off
/// `side`'s edge. Along a vertical edge the groups stack, the hairlines
/// lie flat, the battery is its glyph and the clock its hours over its
/// minutes.
pub(crate) fn right(
    hide: impl Fn() + 'static,
    upower: Option<Upower>,
    tray: Option<TrayPart>,
    osk: Option<Osk>,
    vertical: bool,
    side: Side,
) -> AnyElement {
    let now = signal(clock());
    set_interval(Duration::from_secs(1), move || now.set(clock()));
    let mut group = if vertical {
        view().flex_col().items_center().w_full()
    } else {
        view().flex_row().items_center().h_full()
    };
    if let Some(part) = tray {
        group = group.child(ui::text::separator(vertical)).child(tray::tray(
            part.tray,
            part.menus,
            part.display,
            part.width,
            vertical,
        ));
    }
    if let Some(upower) = upower {
        group = group
            .child(ui::text::separator(vertical))
            .child(battery::battery(upower, vertical));
    }
    if let Some(graphics) = system::graphics(vertical) {
        group = group.child(ui::text::separator(vertical)).child(graphics);
    }
    group = group
        .child(ui::text::separator(vertical))
        .child(system::memory(vertical));
    let time = if vertical {
        let hours = move || now.get().chars().take(2).collect::<String>();
        let minutes = move || now.get().chars().skip(3).take(2).collect::<String>();
        view()
            .flex_col()
            .items_center()
            .child(ui::text::label(hours, theme::colors::TEXT))
            .child(ui::text::label(minutes, theme::colors::TEXT))
            .into_element()
    } else {
        text(now)
            .text_size(px(theme::TEXT))
            .number_of_lines(1)
            .tabular_nums()
            .text_color(theme::colors::TEXT)
            .px(px(10.0))
            .into_element()
    };
    group
        .child(ui::text::separator(vertical))
        .child(time)
        .children(osk.map(|osk| keyboard::toggle(osk, vertical)))
        .child(
            bar_button()
                .vertical(vertical)
                .accessibility_label("Hide the bar")
                .on_press(hide)
                .child(ui::text::label(side.hide_glyph(), theme::colors::MUTED)),
        )
        .into_element()
}

/// Now, as the strip shows it.
fn clock() -> SharedString {
    chrono::Local::now().format("%H:%M:%S").to_string().into()
}
