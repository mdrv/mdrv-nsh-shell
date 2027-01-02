//! The clock, in the machine's time zone, the keyboard, and the way to
//! hide the strip: hovering the clock shows the weekday and the date
//! beside it (on the edge opposite the strip's), pressing it opens the
//! month's calendar there.

use std::time::Duration;

use chrono::Datelike;
use nsh_core::{
    desktop::{Display, WindowKind},
    element::{AnyElement, ElementRef, SharedString, effect, overlay, spawn, timer},
    overlay::{Align, Placement},
    prelude::*,
};
use nsh_osk::Osk;
use nsh_upower::Upower;

use super::{
    Side, TrayPart, battery, control, emoji, keyboard, system, tray,
    ui::{self, bar_button, theme},
};
use crate::{
    config::{Locale, Part},
    ui::theme::Palette,
};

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
/// modules the settings list after the active window's title, in their
/// order — the tray's items, the battery, the machine's memory and its
/// graphics memory, the clock, the keyboard (each when there is one to
/// show) — then the ways to the emoji, the controls and out of view, the
/// hide button, which points off `side`'s edge. A hairline stands
/// between whatever two modules are shown. Along a vertical edge the
/// groups stack, the hairlines lie flat, the battery is its glyph and
/// the clock its hours over its minutes.
pub(crate) fn right(
    parts: &[Part],
    hide: impl Fn() + 'static,
    upower: Option<Upower>,
    tray: Option<TrayPart>,
    osk: Option<Osk>,
    vertical: bool,
    side: Side,
    on_screen: usize,
    showing: Showing,
    emoji: Signal<Option<usize>>,
    control: Signal<Option<usize>>,
    anchor: ElementRef,
    palette: &Palette,
) -> AnyElement {
    let now = signal(clock());
    set_interval(Duration::from_secs(1), move || now.set(clock()));
    let mut group = if vertical {
        view().flex_col().items_center().w_full()
    } else {
        view().flex_row().items_center().h_full()
    };
    let mut shown: Vec<AnyElement> = Vec::new();
    for part in parts {
        let mut pieces: Vec<AnyElement> = Vec::new();
        match part {
            Part::Tray => {
                if let Some(part) = tray.clone() {
                    pieces.push(tray::tray(
                        part.tray,
                        part.menus,
                        part.display,
                        part.width,
                        vertical,
                        palette,
                    ));
                }
            }
            Part::Battery => {
                if let Some(upower) = upower.clone() {
                    pieces.push(battery::battery(upower, vertical, palette));
                }
            }
            Part::System => {
                if let Some(graphics) = system::graphics(vertical, palette) {
                    pieces.push(graphics);
                }
                pieces.push(system::memory(vertical, palette));
            }
            Part::Clock => pieces.push(time(
                now,
                showing,
                on_screen,
                anchor.clone(),
                vertical,
                palette,
            )),
            _ => {}
        }
        if pieces.is_empty() {
            continue;
        }
        if !shown.is_empty() {
            shown.push(ui::text::separator(vertical, *palette));
        }
        shown.extend(pieces);
    }
    for piece in shown {
        group = group.child(piece);
    }
    group
        .children(
            parts
                .contains(&Part::Keyboard)
                .then(|| osk)
                .flatten()
                .map(|osk| keyboard::toggle(osk, vertical, palette)),
        )
        .child(emoji::toggle(emoji, vertical, on_screen, palette))
        .child(control::toggle(control, vertical, on_screen, palette))
        .child(
            bar_button()
                .colors(*palette)
                .vertical(vertical)
                .accessibility_label("Hide the bar")
                .on_press(hide)
                .child(ui::text::label(side.hide_glyph(), palette.muted)),
        )
        .into_element()
}

/// The strip's time: hovering it shows the date beside the strip,
/// pressing it the calendar. The listeners sit on the text itself: a
/// bare view around it has no size of its own, and a view the pick
/// misses hears none of the mouse. Leaving the clock clears the date's
/// preview — the popup's own scrim closes it too, whichever surface the
/// compositor hands the pointer: Hyprland does not always move it onto
/// the popup when the popup maps, and does not always keep it on the
/// strip either. The time carries the ref the date's and the calendar's
/// windows anchor their cards to: an overlay in either window, placed
/// beside this element as the two windows lie on the screen.
fn time(
    now: Signal<SharedString>,
    showing: Showing,
    on_screen: usize,
    anchor: ElementRef,
    vertical: bool,
    palette: &Palette,
) -> AnyElement {
    let (entered, picked) = (showing, showing);
    let entered = move |_: &nsh_core::element::MouseEvent| {
        entered.set(Some((on_screen, Popup::Date)));
    };
    let picked = move || picked.set(Some((on_screen, Popup::Calendar)));
    if vertical {
        let (enter_top, pick_top) = (entered, picked);
        let (enter_bottom, pick_bottom) = (entered, picked);
        view()
            .flex_col()
            .items_center()
            .element_ref(&anchor)
            .child(
                text(move || now.get().chars().take(2).collect::<String>())
                    .font_family(theme::FONT)
                    .text_size(px(theme::TEXT))
                    .number_of_lines(1)
                    .text_color(palette.text)
                    .on_mouse_enter(enter_top)
                    .on_press(pick_top),
            )
            .child(
                text(move || now.get().chars().skip(3).take(2).collect::<String>())
                    .font_family(theme::FONT)
                    .text_size(px(theme::TEXT))
                    .number_of_lines(1)
                    .text_color(palette.text)
                    .on_mouse_enter(enter_bottom)
                    .on_press(pick_bottom),
            )
            .into_element()
    } else {
        view()
            .element_ref(&anchor)
            .child(
                text(now)
                    .text_size(px(theme::TEXT))
                    .number_of_lines(1)
                    .tabular_nums()
                    .text_color(palette.text)
                    .px(px(10.0))
                    .on_mouse_enter(entered)
                    .on_press(picked),
            )
            .into_element()
    }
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
    clock: ElementRef,
    palette: &Palette,
) -> AnyElement {
    let width = display.bounds.size.width.0;
    let height = display.bounds.size.height.0;
    let (opened, placed, placed_side, cards_locale, cards_clock) =
        (showing, showing, side, locale, clock);
    let colors = *palette;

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
                        .pointer_events(PointerEvents::BoxNone)
                        // A wash over the whole screen: a first frame with
                        // nothing to paint never commits, and the window
                        // never maps. Two percent is imperceptible; the
                        // calendar and the emoji picker carry the same.
                        .child(crate::ui::scrim::dismiss(
                            placed_side.get(),
                            (width, height),
                            Some(colors.painted(0.02)),
                            move || scrim.set(None),
                        ))
                        .child({
                            let card = view()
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
                                .child(date_card(cards_locale, colors));
                            beside_clock(cards_clock, placed_side, card)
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
    clock: ElementRef,
    palette: &Palette,
) -> AnyElement {
    let (width, height) = (display.bounds.size.width.0, display.bounds.size.height.0);
    let (placed, cards_locale, placed_side, placed_month, cards_clock) =
        (showing, locale, side, month, clock);
    let colors = *palette;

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
                        .pointer_events(PointerEvents::BoxNone)
                        .child(crate::ui::scrim::dismiss(
                            placed_side.get(),
                            (width, height),
                            Some(colors.painted(0.02)),
                            close,
                        ))
                        .child(beside_clock(
                            cards_clock,
                            placed_side,
                            calendar_card(placed_month, cards_locale, colors),
                        ))
                        .into_element(),
                )
            })
        })
        .into_element()
}

/// A card beside the clock: an overlay anchored to the clock's element,
/// which lies in the strip's window while the card lies in its own, each
/// taken as the compositor laid it. Off the strip's edge (over a bottom
/// strip, under a top one, right of a left one), its end at the clock's;
/// where that side has no room, the overlay flips, as overlays do. The
/// core holds a card whose window has not said where it lies — parked
/// off the screen until the report comes — so the first frame it paints
/// is a placed one.
fn beside_clock(
    clock: ElementRef,
    side: Signal<Side>,
    card: impl nsh_core::element::IntoElement,
) -> AnyElement {
    overlay()
        .anchor_content(&clock)
        .placement(move || match side.get() {
            Side::Top => Placement::Bottom,
            Side::Left => Placement::Right,
            Side::Right => Placement::Left,
            Side::Bottom => Placement::Top,
        })
        .align(Align::End)
        .offset(px(theme::GAP))
        .child(card)
        .into_element()
}

/// A panel card: the popup surface itself.
fn card(colors: Palette) -> nsh_core::element::View {
    view()
        .flex_col()
        .p(px(12.0))
        .rounded(px(theme::RADIUS))
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
        .shadow_2xl()
}

/// The date card: the weekday and the date, as of now.
fn date_card(locale: Signal<Locale>, colors: Palette) -> AnyElement {
    card(colors)
        .w(px(280.0))
        .h(px(64.0))
        .justify_center()
        .child(dynamic(move || {
            let date = chrono::Local::now().date_naive();
            Some(ui::text::label(date_of(date, locale.get()), colors.text))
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
fn calendar_card(month: Signal<i32>, locale: Signal<Locale>, colors: Palette) -> AnyElement {
    card(colors)
        .w(px(CELL * 7.0 + 24.0))
        .h(px(24.0 + 44.0 + 6.0 + 20.0 + 6.0 + 6.0 * CELL))
        .gap(px(6.0))
        .child(header(month, locale, colors))
        .child(dynamic(move || {
            let (_, _, days_short) = names(locale.get());
            view().flex_row().children(days_short.map(|name| {
                view()
                    .w(px(CELL))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(ui::text::label(name, colors.muted))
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
                            colors.text
                        } else {
                            colors.muted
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
                                .bg(colors.active)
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
fn header(month: Signal<i32>, locale: Signal<Locale>, colors: Palette) -> AnyElement {
    let (back, on) = (month, month);
    view()
        .flex_row()
        .items_center()
        .child(
            bar_button()
                .colors(colors)
                .vertical(false)
                .accessibility_label("The month before")
                .on_press(move || back.set(back.get().saturating_sub(1)))
                .child(ui::text::label("\u{e5e7}", colors.muted)),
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
                        colors.text,
                    ))
                })),
        )
        .child(
            bar_button()
                .colors(colors)
                .vertical(false)
                .accessibility_label("The month after")
                .on_press(move || on.set(on.get().saturating_add(1)))
                .child(ui::text::label("\u{e5e8}", colors.muted)),
        )
        .into_element()
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::{Locale, date_of};

    #[test]
    fn the_date_says_itself_in_each_locale() {
        // A Thursday: the short name in English, the full one in
        // Indonesian.
        let day = NaiveDate::from_ymd_opt(2026, 12, 3).expect("a date");
        assert_eq!(date_of(day, Locale::En), "Thu, 3 December 2026");
        assert_eq!(date_of(day, Locale::Id), "Kamis, 3 Desember 2026");
    }

    #[test]
    fn the_date_says_the_day_it_lands_on() {
        // A year's first day and a leap day: the months counted from zero
        // and the leap land where they should.
        let new_year = NaiveDate::from_ymd_opt(2027, 1, 1).expect("a date");
        assert_eq!(date_of(new_year, Locale::En), "Fri, 1 January 2027");
        let leap = NaiveDate::from_ymd_opt(2028, 2, 29).expect("a date");
        assert_eq!(date_of(leap, Locale::Id), "Selasa, 29 Februari 2028");
    }
}
