//! The clock, in the machine's time zone, the keyboard, and the way to
//! hide the strip.

use std::time::Duration;

use nsh_core::{element::AnyElement, prelude::*};
use nsh_osk::Osk;
use nsh_upower::Upower;

use super::ui::{self, bar_button, theme};
use super::{TrayPart, battery, keyboard, tray};

/// The right end of the strip: the battery (when there is one to show),
/// a hairline, the clock, the keyboard (when there is one), the hide button.
pub(crate) fn right(
    hide: impl Fn() + 'static,
    upower: Option<Upower>,
    tray: Option<TrayPart>,
    osk: Option<Osk>,
) -> AnyElement {
    let now = signal(clock());
    set_interval(Duration::from_secs(1), move || now.set(clock()));
    let mut row = view().flex_row().items_center().h_full();
    if let Some(part) = tray {
        row = row.child(ui::text::separator()).child(tray::tray(
            part.tray,
            part.menus,
            part.display,
            part.width,
        ));
    }
    if let Some(upower) = upower {
        row = row
            .child(ui::text::separator())
            .child(battery::battery(upower));
    }
    row.child(ui::text::separator())
        .child(
            text(now)
                .text_size(px(theme::TEXT))
                .number_of_lines(1)
                .tabular_nums()
                .text_color(theme::colors::TEXT)
                .px(px(10.0)),
        )
        .children(osk.map(keyboard::toggle))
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
