//! The clock, in the machine's time zone, the keyboard, and the way to
//! hide the strip: hovering the clock shows the weekday and the date
//! beside it (on the edge opposite the strip's), pressing it opens the
//! month's calendar there.

use std::time::Duration;

use chrono::Datelike;
use nsh_core::{
    desktop::{Display, WindowKind},
    element::{AnyElement, SharedString, effect, spawn, timer},
    prelude::*,
};
use nsh_osk::Osk;
use nsh_upower::Upower;

use super::ui::{self, bar_button, theme};
use super::{Side, TrayPart, battery, emoji, keyboard, system, tray};
use crate::config::Locale;

/// How far the popup sits from the screen's end, over the clock.
const CLOCK_INSET: f32 = 160.0;

/// One calendar day's cell.
const CELL: f32 = 40.0;

/// The month's names, as the calendar shows them.
/// The months' names, January first, per locale.
const MONTHS: [[&str; 12]; 2] = [
    // crate::config::Locale::En
    [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    // crate::config::Locale::Id
    [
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
    ],
];

/// The days' names, Monday first, as the date shows them, per locale.
const DAYS: [[&str; 7]; 2] = [
    // En
    [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ],
    // Id
    [
        "Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu", "Minggu",
    ],
];

/// The days' short names, Monday first, as the date shows them, per
/// locale.
const DAY_SHORT: [[&str; 7]; 2] = [
    // En
    ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    // Id
    ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"],
];

/// The names of a locale: its months, its days, its days' short forms.
fn names(
    locale: Locale,
) -> (
    &'static [&'static str; 12],
    &'static [&'static str; 7],
    &'static [&'static str; 7],
) {
    match locale {
        Locale::En => (&MONTHS[0], &DAYS[0], &DAY_SHORT[0]),
        Locale::Id => (&MONTHS[1], &DAYS[1], &DAY_SHORT[1]),
    }
}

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
    emoji: Signal<Option<usize>>,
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
    let (entered, picked) = (showing, showing);
    let entered = move |_: &nsh_core::element::MouseEvent| {
        entered.set(Some((on_screen, Popup::Date)));
    };
    // Leaving the clock clears the date's preview. The popup's own scrim
    // closes it too, whichever surface the compositor hands the pointer:
    // Hyprland does not always move it onto the popup when the popup
    // maps, and does not always keep it on the strip either.
    let picked = move || picked.set(Some((on_screen, Popup::Calendar)));
    let time = if vertical {
        let (enter_top, pick_top) = (entered, picked);
        let (enter_bottom, pick_bottom) = (entered, picked);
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
                    .on_press(pick_top),
            )
            .child(
                text(move || now.get().chars().skip(3).take(2).collect::<String>())
                    .font_family(theme::FONT)
                    .text_size(px(theme::TEXT))
                    .number_of_lines(1)
                    .text_color(theme::colors::TEXT)
                    .on_mouse_enter(enter_bottom)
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
            .on_press(picked)
            .into_element()
    };
    group
        .child(ui::text::separator(vertical))
        .child(time)
        .children(osk.map(|osk| keyboard::toggle(osk, vertical)))
        .child(emoji::toggle(emoji, vertical, on_screen))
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
/// The date's preview beside the clock: a card-sized window anchored to
/// the strip's edge over the clock, open only while the date shows. Its
/// pointer events are box-none, so the card itself takes a press (which
/// moves to the calendar) and everything else passes through - hovering
/// off the clock still reaches the strip, whose leave closes the card.
pub(crate) fn preview_window(
    showing: Showing,
    display: &Display,
    index: usize,
    side: Signal<Side>,
    locale: Signal<Locale>,
) -> AnyElement {
    let width = display.bounds.size.width.0;
    let height = display.bounds.size.height.0;
    let (opened, placed, placed_side, cards_locale) = (showing, showing, side, locale);

    // The tray's menus' twin: the whole screen at the menu layer, the
    // same root, the same scrim, the card inside a dynamic like the menu
    // panel is. Pressing the card opens the calendar; pressing the scrim
    // puts the card away.
    // The card puts itself away a moment after it shows, unless its
    // press already turned it into the calendar. The effect arms the
    // task whenever the date shows, whether or not the window ever got
    // to render: a card that never closes would sit over the clock and
    // take its hover forever.
    effect({
        let placed = placed.clone();
        move || {
            if matches!(placed.get(), Some((screen, Popup::Date)) if screen == index) {
                let placed = placed.clone();
                spawn(async move {
                    timer(Duration::from_secs(2)).await;
                    if matches!(placed.get(), Some((screen, Popup::Date)) if screen == index) {
                        placed.set(None);
                    }
                });
            }
        }
    });
    nsh_core::element::desktop::window()
        .id(format!("date-{index}"))
        .kind(WindowKind::Panel)
        .display(display.id)
        .default_size(nsh_core::geometry::size(px(width), px(height)))
        .attributes(crate::modules::tray::menu_layer())
        .open(move || {
            opened
                .get()
                .is_some_and(|(screen, popup)| screen == index && matches!(popup, Popup::Date))
        })
        .content(move || {
            let scrim = placed.clone();
            // Nothing mounts while the date is away: a closed window's
            // views keep their place in the pick tree, and a full-screen
            // scrim left mounted would take the clock's hover forever.
            dynamic(move || {
                if !matches!(placed.get(), Some((screen, Popup::Date)) if screen == index) {
                    return None;
                }
                let scrim = scrim.clone();
                Some(
                    view()
                        .w_full()
                        .h_full()
                        // A wash over the whole screen: a first frame with
                        // nothing to paint never commits, and the window
                        // never maps. Two percent is imperceptible; the
                        // calendar and the emoji picker carry the same.
                        .child(
                            view()
                                .w_full()
                                .h_full()
                                .bg(theme::bar(0.02))
                                .on_press(move || scrim.set(None)),
                        )
                        .child({
                            let card = view().absolute().child(
                                view()
                                    .w(px(280.0))
                                    .h(px(64.0))
                                    .on_press({
                                        let placed = placed.clone();
                                        move || {
                                            if let Some((screen, Popup::Date)) = placed.get() {
                                                placed.set(Some((screen, Popup::Calendar)));
                                            }
                                        }
                                    })
                                    .child(date_card(cards_locale)),
                            );
                            match placed_side.get() {
                                Side::Top => card.top(px(theme::HEIGHT)).right(px(CLOCK_INSET)),
                                Side::Left => {
                                    card.left(px(theme::HEIGHT)).bottom(px(theme::HEIGHT))
                                }
                                Side::Right => {
                                    card.right(px(theme::HEIGHT)).bottom(px(theme::HEIGHT))
                                }
                                Side::Bottom => {
                                    card.bottom(px(theme::HEIGHT)).right(px(CLOCK_INSET))
                                }
                            }
                        })
                        .into_element(),
                )
            })
        })
        .into_element()
}

/// The month's calendar beside the clock: the whole screen at the menu
/// layer with a scrim (like the tray's menus are), open only while the
/// calendar shows. A press on the scrim closes it.
pub(crate) fn calendar_window(
    showing: Showing,
    display: &Display,
    index: usize,
    side: Signal<Side>,
    locale: Signal<Locale>,
    month: Signal<i32>,
) -> AnyElement {
    let (width, height) = (display.bounds.size.width.0, display.bounds.size.height.0);
    let (placed, cards_locale, placed_side, placed_month) = (showing, locale, side, month);

    nsh_core::element::desktop::window()
        .id(format!("cal-{index}"))
        .kind(WindowKind::Panel)
        .display(display.id)
        .default_size(nsh_core::geometry::size(px(width), px(height)))
        .attributes(|| crate::modules::tray::menu_layer())
        .open(move || {
            placed
                .get()
                .is_some_and(|(screen, popup)| screen == index && matches!(popup, Popup::Calendar))
        })
        .content(move || {
            let close = {
                let placed = placed.clone();
                move || placed.set(None)
            };
            // Nothing mounts while the calendar is away, for the same
            // reason the date's window mounts nothing: a closed window's
            // scrim would take the screen's presses forever.
            dynamic(move || {
                if !matches!(placed.get(), Some((screen, Popup::Calendar)) if screen == index) {
                    return None;
                }
                let close = close.clone();
                Some(
                    view()
                        .w_full()
                        .h_full()
                        .child(
                            view()
                                .w_full()
                                .h_full()
                                .bg(theme::bar(0.02))
                                .on_press(close),
                        )
                        .child(card_at(
                            placed_side.get(),
                            calendar_card(placed_month, cards_locale),
                        ))
                        .into_element(),
                )
            })
        })
        .into_element()
}

/// The layer attributes of the preview: anchored to the strip's edge,
/// pushed off it by the strip's height and in from the clock's corner by
/// [`CLOCK_INSET`].
/// Positions an absolutely-laid-out card next to the strip's clock for
/// the given edge, inside a full-screen window.
fn card_at(side: Side, card: impl nsh_core::element::IntoElement) -> nsh_core::element::AnyElement {
    let card = view().absolute().child(card);
    match side {
        Side::Top => card.top(px(theme::HEIGHT)).right(px(CLOCK_INSET)),
        Side::Left => card.left(px(theme::HEIGHT)).bottom(px(theme::HEIGHT)),
        Side::Right => card.right(px(theme::HEIGHT)).bottom(px(theme::HEIGHT)),
        Side::Bottom => card.bottom(px(theme::HEIGHT)).right(px(CLOCK_INSET)),
    }
    .into_element()
}

/// The clear view over where the clock sits on a strip on `side`: as wide
/// as the clock's text plus a little room, so the pointer may rest or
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
fn date_card(locale: Signal<Locale>) -> AnyElement {
    card()
        .w(px(280.0))
        .h(px(64.0))
        .justify_center()
        .child(dynamic(move || {
            let date = chrono::Local::now().date_naive();
            Some(ui::text::label(
                date_of(date, locale.get()),
                theme::colors::TEXT,
            ))
        }))
        .into_element()
}

/// A date as the popup shows it: `Thu, 3 December 2026`, or
/// `Kamis, 3 Desember 2026` in Indonesian (the full day's name).
fn date_of(date: chrono::NaiveDate, locale: Locale) -> SharedString {
    let (months, days, days_short) = names(locale);
    let index = date.weekday().num_days_from_monday() as usize;
    let day_name = match locale {
        Locale::En => days_short[index],
        Locale::Id => days[index],
    };
    format!(
        "{day_name}, {day} {month} {year}",
        day = date.day(),
        month = months[date.month0() as usize],
        year = date.year(),
    )
    .into()
}

/// The calendar card: the days' names, then the month's days in weeks,
/// its arrows turning the months.
fn calendar_card(month: Signal<i32>, locale: Signal<Locale>) -> AnyElement {
    card()
        .w(px(CELL * 7.0 + 24.0))
        .h(px(24.0 + 44.0 + 6.0 + 20.0 + 6.0 + 6.0 * CELL))
        .gap(px(6.0))
        .child(header(month, locale))
        .child(dynamic(move || {
            let (_, _, days_short) = names(locale.get());
            view().flex_row().children(days_short.map(|name| {
                view()
                    .w(px(CELL))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(ui::text::label(name, theme::colors::MUTED))
            }))
        }))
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
fn header(month: Signal<i32>, locale: Signal<Locale>) -> AnyElement {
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
                        format!(
                            "{} {}",
                            names(locale.get()).0[month_of.month0() as usize],
                            month_of.year()
                        ),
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
