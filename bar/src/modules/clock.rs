//! The clock, in the machine's time zone, the keyboard, and the way to
//! hide the strip: hovering the clock shows the weekday and the date
//! beside it (on the edge opposite the strip's), pressing it opens the
//! month's calendar there.

use std::time::Duration;

use chrono::Datelike;
use nsh_core::{
    desktop::{Display, WindowKind, WindowPointerEvents},
    element::{AnyElement, SharedString, dynamic},
    prelude::*,
};
use nsh_osk::Osk;
use nsh_upower::Upower;

use super::ui::{self, bar_button, theme};
use super::{Side, TrayPart, battery, keyboard, system, tray};

/// How far the popup sits from the screen's end, over the clock.
const CLOCK_INSET: f32 = 160.0;

/// One calendar day's cell.
const CELL: f32 = 40.0;

/// The month's names, as the calendar shows them.
const MONTHS: [&str; 12] = [
    "Januari",
    "Februari",
    "Maret",
    "April",
    "Mei",
    "Juni",
    "Juli",
    "Agustus",
    "September",
    "Oktober",
    "November",
    "Desember",
];

/// The days' names, Monday first, as the date shows them.
const DAYS: [&str; 7] = [
    "Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu", "Minggu",
];

/// The days' short names, Monday first, as the calendar's header has them.
const DAY_SHORT: [&str; 7] = ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"];

/// What the clock shows beside itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Popup {
    /// The weekday and the date.
    Date,
    /// The month's calendar, its months turned by the arrows.
    Calendar,
}

/// Which screen's clock shows what, or nothing.
pub(crate) type Showing = Signal<Option<(usize, Popup)>>;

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
    on_screen: usize,
    showing: Showing,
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
    // Hovering the time shows the date beside the strip, pressing it the
    // calendar. The listeners sit on the text itself: a bare view around
    // it has no size of its own, and a view the pick misses hears none of
    // the mouse.
    let (entered, left, picked) = (showing, showing, showing);
    let entered = move |_: &nsh_core::element::MouseEvent| {
        log::info!("the clock on screen {on_screen} is hovered");
        entered.set(Some((on_screen, Popup::Date)));
    };
    let left = move |_: &nsh_core::element::MouseEvent| {
        if left.get() == Some((on_screen, Popup::Date)) {
            left.set(None);
        }
    };
    let picked = move || picked.set(Some((on_screen, Popup::Calendar)));
    let time = if vertical {
        let (enter_top, leave_top, pick_top) = (entered, left, picked);
        let (enter_bottom, leave_bottom, pick_bottom) = (entered, left, picked);
        view()
            .flex_col()
            .items_center()
            .child(
                text(move || now.get().chars().take(2).collect::<String>())
                    .font_family(theme::FONT)
                    .text_size(px(theme::TEXT))
                    .number_of_lines(1)
                    .text_color(theme::colors::TEXT)
                    .on_mouse_enter(enter_top)
                    .on_mouse_leave(leave_top)
                    .on_press(pick_top),
            )
            .child(
                text(move || now.get().chars().skip(3).take(2).collect::<String>())
                    .font_family(theme::FONT)
                    .text_size(px(theme::TEXT))
                    .number_of_lines(1)
                    .text_color(theme::colors::TEXT)
                    .on_mouse_enter(enter_bottom)
                    .on_mouse_leave(leave_bottom)
                    .on_press(pick_bottom),
            )
            .into_element()
    } else {
        text(now)
            .text_size(px(theme::TEXT))
            .number_of_lines(1)
            .tabular_nums()
            .text_color(theme::colors::TEXT)
            .px(px(10.0))
            .on_mouse_enter(entered)
            .on_mouse_leave(left)
            .on_press(picked)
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

/// The clock's popup window of screen `index`: the whole screen, clear
/// except the panel, so a press anywhere on it moves the popup from the
/// date to the calendar, or closes it. It is a layer of the overlay
/// level, over the strip, and opens with the screen's size (a layer
/// window opened late keeps the size it first commits with). The panel
/// sits a strip's height from the edge the strip lies on (`side`), over
/// the clock's end of the screen.
pub(crate) fn popup_window(
    showing: Showing,
    display: &Display,
    index: usize,
    side: Signal<Side>,
) -> AnyElement {
    let (width, height) = (display.bounds.size.width.0, display.bounds.size.height.0);
    let (placed, month, booted) = (showing, signal(0), signal(false));
    let (boot, cover) = (booted, showing);
    // The first paint gives the compositor a buffer to map the window by
    // (a paintless window never maps); a moment later the window paints
    // its scrim and its panel only where a panel shows.
    set_timeout(Duration::from_millis(600), {
        let booted = booted.clone();
        move || booted.set(true)
    });
    nsh_core::element::desktop::window()
        .id(format!("date-{index}"))
        .kind(WindowKind::Panel)
        .display(display.id)
        .default_size(nsh_core::geometry::size(px(width), px(height)))
        // Always open: a window opened after the start never maps over
        // the layer shell. When nothing shows, or only the date's
        // preview, the window paints (almost) nothing and takes no
        // pointer; the calendar's scrim takes the pointer, and a press
        // anywhere on it closes the calendar.
        .open(true)
        .attributes(move || {
            let mut attributes = crate::modules::tray::menu_layer();
            // While nothing shows, or only the date's preview, the
            // pointer passes through the whole window: the strip under it
            // keeps the pointer, so hovering off the clock still closes
            // the preview. The calendar takes it, its scrim closing it.
            // This is `None` when the window opens (the root takes
            // nothing then, and a `box-none` window whose root is not
            // laid out yet would keep the whole surface's input region).
            attributes.pointer_events = Some(match placed.get() {
                Some((_, Popup::Calendar)) => WindowPointerEvents::BoxNone,
                _ => WindowPointerEvents::None,
            });
            attributes
        })
        .content(move || {
            // The content runs once, so everything that changes sits in
            // one dynamic: the first paint gives the compositor a buffer
            // to map the window by (a paintless window never maps); a
            // moment later the window shows the scrim and the panel, or
            // nothing.
            let boot = boot.clone();
            view().w_full().h_full().child(dynamic(move || {
                if !boot.get() {
                    return view().w_full().h_full().bg(theme::bar(0.02)).into_element();
                }
                // The scrim takes the press as a child: a `box-none`
                // window's root takes none itself, so its own press
                // would never count.
                let advance = cover;
                view()
                    .w_full()
                    .h_full()
                    .child(view().w_full().h_full().on_press(move || {
                        advance.set(match advance.get() {
                            Some((screen, Popup::Date)) => Some((screen, Popup::Calendar)),
                            _ => None,
                        });
                    }))
                    .child(dynamic(move || {
                        let Some((screen, popup)) =
                            placed.get().filter(|(screen, _)| *screen == index)
                        else {
                            return None;
                        };
                        let panel = view().absolute().child(match popup {
                            Popup::Date => date_card(),
                            Popup::Calendar => calendar_card(month),
                        });
                        Some(match side.get() {
                            Side::Top => panel.top(px(theme::HEIGHT)).right(px(CLOCK_INSET)),
                            Side::Left => panel.left(px(theme::HEIGHT)).bottom(px(theme::HEIGHT)),
                            Side::Right => panel.right(px(theme::HEIGHT)).bottom(px(theme::HEIGHT)),
                            Side::Bottom => panel.bottom(px(theme::HEIGHT)).right(px(CLOCK_INSET)),
                        })
                    }))
                    .into_element()
            }))
        })
        .into_element()
}

/// A panel card: the popup surface itself.
fn card() -> nsh_core::element::View {
    view()
        .flex_col()
        .p(px(12.0))
        .rounded(px(theme::RADIUS))
        .bg(theme::colors::SURFACE)
        .border_1()
        .border_color(theme::colors::BORDER)
        .shadow_lg()
}

/// The date card: the weekday and the date, as of now.
fn date_card() -> AnyElement {
    card()
        .w(px(280.0))
        .h(px(64.0))
        .justify_center()
        .child(dynamic(move || {
            let date = chrono::Local::now().date_naive();
            Some(ui::text::label(date_of(date), theme::colors::TEXT))
        }))
        .into_element()
}

/// A date as the popup shows it: `Selasa, 2 Desember 2026`.
fn date_of(date: chrono::NaiveDate) -> SharedString {
    format!(
        "{day_name}, {day} {month} {year}",
        day_name = DAYS[date.weekday().num_days_from_monday() as usize],
        day = date.day(),
        month = MONTHS[date.month0() as usize],
        year = date.year(),
    )
    .into()
}

/// The calendar card: the days' names, then the month's days in weeks,
/// its arrows turning the months.
fn calendar_card(month: Signal<i32>) -> AnyElement {
    card()
        .w(px(CELL * 7.0 + 24.0))
        .h(px(24.0 + 44.0 + 6.0 + 20.0 + 6.0 + 6.0 * CELL))
        .gap(px(6.0))
        .child(header(month))
        .child(view().flex_row().children(DAY_SHORT.map(|name| {
            view()
                .w(px(CELL))
                .flex()
                .items_center()
                .justify_center()
                .child(ui::text::label(name, theme::colors::MUTED))
        })))
        .child(dynamic(move || {
            let offset = month.get();
            let today = chrono::Local::now().date_naive();
            let shifted = if offset >= 0 {
                today.checked_add_months(chrono::Months::new(offset as u32))?
            } else {
                today.checked_sub_months(chrono::Months::new((-offset) as u32))?
            };
            let first = chrono::NaiveDate::from_ymd_opt(shifted.year(), shifted.month(), 1)?;
            let lead = first.weekday().num_days_from_monday();
            let days = first.num_days_in_month() as u32;
            let mut weeks: Vec<AnyElement> = Vec::new();
            let mut week = view().flex_row().gap(px(2.0));
            for index in 0..lead + days {
                let day = index as i32 - lead as i32 + 1;
                let cell = if (1..=days as i32).contains(&day) {
                    let day = day as u32;
                    let label = ui::text::label(
                        day.to_string(),
                        if day == shifted.day() {
                            theme::colors::TEXT
                        } else {
                            theme::colors::MUTED
                        },
                    );
                    let cell = view()
                        .w(px(CELL))
                        .h(px(CELL))
                        .flex()
                        .items_center()
                        .justify_center();
                    if day == shifted.day() {
                        cell.child(
                            view()
                                .w(px(CELL - 8.0))
                                .h(px(CELL - 8.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(theme::RADIUS))
                                .bg(theme::colors::ACTIVE)
                                .child(label),
                        )
                    } else {
                        cell.child(label)
                    }
                } else {
                    view().w(px(CELL)).h(px(CELL))
                };
                week = week.child(cell);
                if (index + 1) % 7 == 0 {
                    weeks.push(week.into_element());
                    week = view().flex_row().gap(px(2.0));
                }
            }
            if (lead + days) % 7 != 0 {
                weeks.push(week.into_element());
            }
            Some(view().flex_col().gap(px(2.0)).children(weeks))
        }))
        .into_element()
}

/// The calendar's header: the month turned back, its name and year, and
/// the month turned on.
fn header(month: Signal<i32>) -> AnyElement {
    let (back, on) = (month, month);
    view()
        .flex_row()
        .items_center()
        .child(
            bar_button()
                .vertical(false)
                .accessibility_label("The month before")
                .on_press(move || back.set(back.get().saturating_sub(1)))
                .child(ui::text::label("\u{e5e7}", theme::colors::MUTED)),
        )
        .child(
            view()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(dynamic(move || {
                    let today = chrono::Local::now().date_naive();
                    let shifted = if month.get() >= 0 {
                        today.checked_add_months(chrono::Months::new(month.get() as u32))
                    } else {
                        today.checked_sub_months(chrono::Months::new((-month.get()) as u32))
                    };
                    let Some(month_of) = shifted else {
                        return None;
                    };
                    Some(ui::text::label(
                        format!("{} {}", MONTHS[month_of.month0() as usize], month_of.year()),
                        theme::colors::TEXT,
                    ))
                })),
        )
        .child(
            bar_button()
                .vertical(false)
                .accessibility_label("The month after")
                .on_press(move || on.set(on.get().saturating_add(1)))
                .child(ui::text::label("\u{e5e8}", theme::colors::MUTED)),
        )
        .into_element()
}
