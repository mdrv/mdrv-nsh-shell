//! The emoji picker: a layer window over the strip with a tab per group
//! of the emoji and that group's grid; a pick types what it chose.

use std::path::PathBuf;

use nsh_base::{EmojiEntry, EmojiGroupId, EmojiPickerEvent, EmojiSkinTone, emoji_picker, tooltip};
use nsh_core::{
    desktop::{Display, WindowKind},
    element::{AnyElement, SharedString, desktop::window as window_el, dynamic},
    prelude::*,
};
use nsh_osk::Osk;

use super::{
    Side,
    ui::{self, bar_button, theme},
};
use crate::{config::Locale, ui::theme::Palette};

/// How far the panel keeps from the screen's end.
const INSET: f32 = 80.0;

/// The picks kept between the bar's runs: a file beside the config, one
/// JSON array of the bases, the newest first.
fn recent_file() -> Option<PathBuf> {
    Some(crate::config::dir()?.join("recents.json"))
}

/// The picks the file keeps, empty when it does not exist or lies.
pub(crate) fn recent_load() -> Vec<SharedString> {
    let Some(path) = recent_file() else {
        return Vec::new();
    };
    let source = match std::fs::read_to_string(&path) {
        Ok(source) => source,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => {
            log::warn!("osk: the picker's recents unread: {e}; starting without them");
            return Vec::new();
        }
    };
    match serde_json::from_str::<Vec<String>>(&source) {
        Ok(recent) => recent.into_iter().map(SharedString::from).collect(),
        Err(e) => {
            log::warn!("osk: the picker's recents unread: {e}; starting without them");
            Vec::new()
        }
    }
}

/// The load and the save, at a path of the test's choosing.
#[cfg(test)]
pub(crate) fn recent_load_at(path: &PathBuf) -> Vec<SharedString> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|source| serde_json::from_str::<Vec<String>>(&source).ok())
        .unwrap_or_default()
        .into_iter()
        .map(SharedString::from)
        .collect()
}

pub(crate) fn recent_save_at(path: &PathBuf, recent: &[SharedString]) {
    let bases: Vec<String> = recent.iter().map(|base| base.to_string()).collect();
    if let Err(e) = std::fs::write(path, serde_json::to_string(&bases).expect("a list")) {
        log::warn!("osk: the picker's recents unwritten: {e}");
    }
}

fn recent_save(recent: &[SharedString]) {
    let Some(path) = recent_file() else {
        return;
    };
    recent_save_at(&path, recent)
}

/// A cell: one emoji, big enough to tell from its neighbours.
const CELL: f32 = 48.0;

/// Cells to a row; the panel is as wide as they are.
const COLUMNS: u32 = 10;

/// The panel's size: the cells' width with its padding, and the tabs, a
/// rule and nine rows of cells.
const PADDING: f32 = 12.0;
const ROWS: u32 = 9;
/// The tabs' row: a touch target to a group, with the pad under it.
const TABS_H: f32 = theme::TARGET;
const TABS_PAD: f32 = 6.0;
/// A tab: as wide as a cell is short, its icon smaller than a key's.
const TAB_WIDTH: f32 = CELL - 4.0;
const TAB_ICON: f32 = 20.0;
/// Between the tabs: ten tabs and nine gaps fit the panel's width.
const TAB_GAP: f32 = 4.0;
const WIDTH: f32 = COLUMNS as f32 * CELL + 2.0 * PADDING;
const HEIGHT: f32 = 2.0 * PADDING + TABS_H + TABS_PAD + theme::SEPARATOR + ROWS as f32 * CELL;

/// The emoji button's glyph, in the Nerd Font.
const EMOJI: &str = "\u{f118}";

/// The tabs: the groups in the data's order, each with an emoji of its
/// own to show it by, and the recent emoji first.
const TABS: [(EmojiGroupId, &str); 10] = [
    (EmojiGroupId::Recent, "\u{23F3}"),
    (EmojiGroupId::SmileysEmotion, "\u{1F600}"),
    (EmojiGroupId::PeopleBody, "\u{1F44B}"),
    (EmojiGroupId::AnimalsNature, "\u{1F43B}"),
    (EmojiGroupId::FoodDrink, "\u{1F354}"),
    (EmojiGroupId::Activities, "\u{26BD}"),
    (EmojiGroupId::TravelPlaces, "\u{1F697}"),
    (EmojiGroupId::Objects, "\u{1F4A1}"),
    (EmojiGroupId::Symbols, "\u{2764}\u{FE0F}"),
    (EmojiGroupId::Flags, "\u{1F6A9}"),
];

/// The strip's emoji button: a press opens the picker over this screen,
/// another closes it.
pub(crate) fn toggle(
    shown: Signal<Option<usize>>,
    vertical: bool,
    on_screen: usize,
    palette: &Palette,
) -> AnyElement {
    let open = shown;
    let colors = *palette;
    bar_button()
        .colors(colors)
        .vertical(vertical)
        .selected(move || open.get() == Some(on_screen))
        .accessibility_label("Emoji")
        .tooltip(tooltip().child(ui::text::tip("Emoji", colors)))
        .on_press(move || {
            if open.get() == Some(on_screen) {
                open.set(None);
            } else {
                open.set(Some(on_screen));
            }
        })
        .child(ui::text::icon(EMOJI, palette.text))
        .into_element()
}

/// The picker's layer window: the shape the tray's menu proved, opened
/// only while shown. A pick types the emoji through the keyboard's wire
/// into the window that holds the focus, which stays the app's: the
/// window never takes the keyboard, so there is no search to type into.
pub(crate) fn picker_window(
    shown: Signal<Option<usize>>,
    osk: Osk,
    display: &Display,
    index: usize,
    side: Signal<Side>,
    locale: Signal<Locale>,
    recent: Signal<Vec<SharedString>>,
    palette: &Palette,
) -> AnyElement {
    let opened = shown;
    let colors = *palette;
    let width = display.bounds.size.width.0;
    let height = display.bounds.size.height.0;
    window_el()
        .id(format!("emoji-{index}"))
        .kind(WindowKind::Panel)
        .display(display.id)
        .default_size(size(px(width), px(height)))
        .attributes(crate::modules::tray::menu_layer())
        .open(move || opened.get() == Some(index))
        .content(move || {
            panel(
                shown,
                osk.clone(),
                side.get(),
                (width, height),
                locale.get(),
                recent,
                index,
                colors,
            )
        })
        .into_element()
}

/// What the window shows: a scrim that closes it, and the card with the
/// tabs and the picker beside the strip's edge.
fn panel(
    shown: Signal<Option<usize>>,
    osk: Osk,
    side: Side,
    screen: (f32, f32),
    locale: Locale,
    recent: Signal<Vec<SharedString>>,
    index: usize,
    colors: Palette,
) -> impl IntoElement {
    let close = shown;
    let mut card = view()
        .absolute()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .flex_col()
        .p(px(PADDING))
        .rounded(px(theme::RADIUS))
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
        .shadow_2xl()
        .child(picker(osk, locale, recent, colors));
    card = match side {
        Side::Top => card.top(px(theme::HEIGHT)).right(px(INSET)),
        Side::Left => card.left(px(theme::HEIGHT)).bottom(px(INSET)),
        Side::Right => card.right(px(theme::HEIGHT)).bottom(px(INSET)),
        Side::Bottom => card.bottom(px(theme::HEIGHT)).right(px(INSET)),
    };
    // Nothing mounts while the picker is away: a closed window's views
    // keep their place in the pick tree, and the full-screen scrim left
    // mounted would take the screen's presses forever.
    dynamic(move || {
        if shown.get() != Some(index) {
            return None;
        }
        let card = card.clone();
        let close = close.clone();
        Some(
            view()
                .w_full()
                .h_full()
                .pointer_events(PointerEvents::BoxNone)
                // The wash keeps the window's first frame painting
                // something: a first frame with nothing to paint never
                // commits, and the window never maps.
                .child(crate::ui::scrim::dismiss(
                    side,
                    screen,
                    Some(colors.painted(0.02)),
                    move || close.set(None),
                ))
                .child(card)
                .into_element(),
        )
    })
}

/// The picker itself, one group at a time under its tab: the emoji of
/// the tab's group fill the rows, a pick types the emoji and keeps its
/// plain form as a recent one. The recents are the picker's own prop, so
/// a pick updates the list in place and the grid keeps its place.
/// The props of [`emoji_cell`].
#[derive(Debug, Clone, PartialEq, Props)]
struct EmojiCellProps {
    /// What the cell shows.
    emoji: Prop<SharedString>,
    /// The palette the cell washes itself with.
    colors: Prop<Palette>,
}

/// One cell of the picker's grid: the emoji at 30 and the pointer's
/// wash, told the same way the keys' is (the platform hears views that
/// listen, not refinements). The cell owns its hover as a component,
/// because a render's closure runs outside the reactive runtime.
#[component]
fn EmojiCell(props: EmojiCellProps) -> impl IntoElement {
    let hovered = signal(false);
    let (wash, enter, leave) = (hovered, hovered, hovered);
    let colors = props.colors.get();
    view()
        .w_full()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(theme::RADIUS))
        .bg(move || {
            if wash.get() {
                colors.hover
            } else {
                theme::colors::CLEAR
            }
        })
        .child(text(props.emoji).text_size(px(30.0)))
        .on_mouse_enter(move |_: &MouseEvent| enter.set(true))
        .on_mouse_leave(move |_: &MouseEvent| leave.set(false))
        .into_element()
}

fn picker(
    osk: Osk,
    locale: Locale,
    recent: Signal<Vec<SharedString>>,
    colors: Palette,
) -> impl IntoElement {
    let group: Signal<EmojiGroupId> = signal(EmojiGroupId::SmileysEmotion);
    let (wire, recents) = (osk, recent);
    let names = tab_names(locale);
    let tabs = view()
        .flex_row()
        .items_center()
        .gap(px(TAB_GAP))
        .h(px(TABS_H + TABS_PAD))
        .pb(px(TABS_PAD))
        .children(
            TABS.iter()
                .zip(names)
                .map(|((id, icon), name)| tab(*id, icon, name, group, colors)),
        );
    emoji_picker()
        .recent(move || recents.get())
        .skin_tone(EmojiSkinTone::None)
        .columns(COLUMNS)
        .searchable(false)
        .groups(move || Some(vec![group.get()]))
        .item_class("size-12")
        .render_item(move |entry: &EmojiEntry| {
            emoji_cell().emoji(entry.emoji.clone()).colors(colors)
        })
        .empty(text(if matches!(locale, Locale::Id) {
            "Emoji yang Anda pilih muncul di sini."
        } else {
            "The emoji you pick show up here."
        }))
        .header(tabs)
        .on_select(move |event: &EmojiPickerEvent| {
            if let EmojiPickerEvent::Select(emoji, base, _tone, _label) = event {
                // A pick goes to the client's text input whole, as the
                // input method hands it: what a keymap can never hold.
                wire.commit_text(emoji);
                recents.update(|recent| {
                    recent.retain(|kept| kept != base);
                    recent.insert(0, base.clone());
                    recent.truncate(24);
                    recent_save(recent);
                });
            }
        })
        .on_cancel(move || {
            recent_save(&[]);
            recent.set(Vec::new())
        })
        .w_full()
        .flex_1()
}

/// The tabs' names, by locale, in the tabs' order.
fn tab_names(locale: Locale) -> [&'static str; 10] {
    match locale {
        Locale::Id => [
            "Terkini",
            "Senyum",
            "Orang",
            "Hewan",
            "Makanan",
            "Aktivitas",
            "Tempat",
            "Benda",
            "Simbol",
            "Bendera",
        ],
        Locale::En => [
            "Recent",
            "Smileys",
            "People",
            "Animals",
            "Food",
            "Activities",
            "Places",
            "Objects",
            "Symbols",
            "Flags",
        ],
    }
}

/// One tab: the group's emoji, lit while its group shows, a press
/// shows that group.
fn tab(
    id: EmojiGroupId,
    icon: &'static str,
    name: &'static str,
    chosen: Signal<EmojiGroupId>,
    colors: Palette,
) -> AnyElement {
    let pressed = chosen;
    view()
        .w(px(TAB_WIDTH))
        .h(px(theme::TARGET))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(theme::RADIUS))
        .bg(move || {
            if chosen.get() == id {
                colors.active
            } else {
                theme::colors::CLEAR
            }
        })
        .hover(|style| style.bg(colors.hover))
        .label(name)
        .on_press(move || pressed.set(id))
        .child(text(SharedString::from(icon)).text_size(px(TAB_ICON)))
        .into_element()
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{Arc, Mutex},
        time::Duration,
    };

    use nsh_base::EmojiGroupId;
    use nsh_core::{desktop::Display, prelude::*};
    use nsh_osk::testing::{Recording, over};
    use nsh_testing::{Headless, windowed_root};

    use super::{
        HEIGHT, Side, TABS, WIDTH, picker, picker_window, recent_load_at, recent_save_at, tab_names,
    };
    use crate::{config::Locale, ui::theme::Palette};

    /// The picker, as the bar composes it, in the card's box: the
    /// grid's emptiness on the device must repro here, headless.
    #[component]
    fn Probe() -> impl IntoElement {
        let osk = over(Box::new(Recording(Arc::new(Mutex::new(Vec::new())))));
        let recent = signal(Vec::<SharedString>::new());
        view().w(px(WIDTH)).h(px(HEIGHT)).flex_col().child(picker(
            osk,
            crate::config::Locale::En,
            recent,
            Palette::default(),
        ))
    }

    #[test]
    fn the_grid_shows_its_cells() {
        let mut app =
            Headless::start(nsh_engine::EngineConfig::new(windowed_root::<Probe>())).unwrap();
        app.first_render().unwrap();
        // A cell: the grid is empty on the device, so this is the
        // question the test asks.
        app.wait_for("role:option").unwrap();
    }

    /// The picker's window, open, as the bar hangs it on a display.
    #[component]
    fn WindowProbe() -> impl IntoElement {
        let osk = over(Box::new(Recording(Arc::new(Mutex::new(Vec::new())))));
        let shown = signal(Some(0usize));
        let side = signal(Side::Bottom);
        let locale = signal(crate::config::Locale::En);
        let recent = signal(Vec::<SharedString>::new());
        let full = Bounds::new(
            Point::new(px(0.0), px(0.0)),
            Size::new(px(1920.0), px(1080.0)),
        );
        let display = Display::new(nsh_core::desktop::DisplayId(0), full, full, true);
        picker_window(
            shown,
            osk,
            &display,
            0,
            side,
            locale,
            recent,
            &Palette::default(),
        )
    }

    #[test]
    fn the_window_s_grid_shows_its_cells() {
        let mut app =
            Headless::start(nsh_engine::EngineConfig::new(windowed_root::<WindowProbe>())).unwrap();
        app.first_render().unwrap();
        app.wait_for("role:option").unwrap();
    }

    /// The same window, closed at first, opened late — as the bar's
    /// toggle opens it on the device.
    #[component]
    fn LateProbe() -> impl IntoElement {
        let osk = over(Box::new(Recording(Arc::new(Mutex::new(Vec::new())))));
        let shown = signal(None::<usize>);
        let open = shown.clone();
        spawn(async move {
            timer(Duration::from_millis(200)).await;
            open.set(Some(0));
        });
        let side = signal(Side::Bottom);
        let locale = signal(crate::config::Locale::En);
        let recent = signal(Vec::<SharedString>::new());
        let full = Bounds::new(
            Point::new(px(0.0), px(0.0)),
            Size::new(px(1920.0), px(1080.0)),
        );
        let display = Display::new(nsh_core::desktop::DisplayId(0), full, full, true);
        picker_window(
            shown,
            osk,
            &display,
            0,
            side,
            locale,
            recent,
            &Palette::default(),
        )
    }

    #[test]
    fn the_grid_shows_its_cells_when_opened_late() {
        let mut app =
            Headless::start(nsh_engine::EngineConfig::new(windowed_root::<LateProbe>())).unwrap();
        app.first_render().unwrap();
        app.wait_for("role:option").unwrap();
    }

    #[test]
    fn the_picks_are_kept_between_the_runs() {
        let dir = tempfile::tempdir().expect("a directory");
        let path = dir.path().join("recents.json");
        // Nothing kept yet: none come back.
        assert!(recent_load_at(&path).is_empty());
        // A save keeps the order, the newest first, across a load.
        let picks: Vec<SharedString> = ["😉", "🥶"].into_iter().map(Into::into).collect();
        recent_save_at(&path, &picks);
        assert_eq!(recent_load_at(&path), picks);
        // A file that lies is not trusted: none come back.
        std::fs::write(&path, "not a list").unwrap();
        assert!(recent_load_at(&path).is_empty());
    }

    #[test]
    fn the_tabs_are_the_groups_the_data_orders() {
        // The recent first, then the data's groups, none twice; a name
        // for each tab, in each locale.
        assert_eq!(TABS[0].0, EmojiGroupId::Recent);
        for (group, _) in TABS {
            assert_eq!(
                TABS.iter().filter(|(other, _)| *other == group).count(),
                1,
                "{group:?}"
            );
        }
        assert_eq!(tab_names(Locale::En).len(), TABS.len());
        assert_eq!(tab_names(Locale::Id).len(), TABS.len());
    }
}
