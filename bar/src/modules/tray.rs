//! The tray: a button per item in the strip, and an item's menu in a
//! window of its own above the strip.

use nsh_core::{
    desktop::{
        Display, WindowAnchor, WindowAttributes, WindowKind, WindowLevel, WindowPointerEvents,
    },
    prelude::*,
};
use nsh_tray::{Entry, IconSource, Toggle, Tray, TrayItem};

use crate::{
    shell::Side,
    ui::{self, bar_button, theme, theme::Palette},
};

/// An icon in the strip, in points.
const ICON: f32 = 20.0;

/// A menu panel's width, the padding around its rows and a row's height.
const MENU_WIDTH: f32 = 220.0;
const MENU_PADDING: f32 = 6.0;
const ROW: f32 = 32.0;

/// A menu's mark (a check or a radio's dot) and the arrow of a row with
/// children, in the Nerd Font.
const CHECK: &str = "\u{f00c}";
const DOT: &str = "\u{f111}";
const ARROW: &str = "\u{f054}";

/// What the menu window of a screen shows: the item whose menu is open,
/// and the panel's left edge in that screen's points.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Open {
    /// The item on the bus (`org.kde.StatusNotifierItem`'s owner).
    pub address: String,
    /// The panel's left edge from the screen's left.
    pub x: f32,
    /// Which screen (`desktop_el::displays()`'s index).
    pub display: usize,
}

/// The open menu, if any; one menu is open at a time.
pub(crate) type Menus = Signal<Option<Open>>;

/// The items in the strip. A tap activates an item (an item that only is
/// a menu opens it), a long press or a right click opens its menu.
/// `width` is the screen's width in points, to keep the panel on it.
pub(crate) fn tray(
    tray: Tray,
    menus: Menus,
    display: usize,
    width: f32,
    vertical: bool,
    palette: &Palette,
) -> AnyElement {
    let items = tray.items();
    let colors = *palette;
    let strip = if vertical {
        view().flex_col().items_center().w_full()
    } else {
        view().flex_row().items_center().h_full()
    };
    strip
        .child(dynamic(move || {
            let items: Vec<_> = items
                .get()
                .into_iter()
                .map(|item| item_button(&tray, item, menus, display, width, vertical, colors))
                .collect();
            let group = if vertical {
                view().flex_col().items_center().w_full()
            } else {
                view().flex_row().items_center().h_full()
            };
            (!items.is_empty()).then(|| group.gap(px(2.0)).children(items))
        }))
        .into_element()
}

/// One item: its icon, and the presses it answers. A press on it notes
/// where it landed, for the menu's panel and the item's own activation.
/// Along a vertical edge the item fills the strip's width and is a target
/// tall instead.
fn item_button(
    tray: &Tray,
    item: TrayItem,
    menus: Menus,
    display: usize,
    width: f32,
    vertical: bool,
    colors: Palette,
) -> AnyElement {
    let label = item.title.clone().unwrap_or_else(|| item.id.clone());
    let shown = icon(&item, colors);
    let at = signal(0.0_f32);
    let (noted, tapped, placed) = (at, at, at);
    let (context_tray, context_item) = (tray.clone(), item.clone());
    let (long_tray, long_item) = (tray.clone(), item.clone());
    let (press_tray, press_item) = (tray.clone(), item.clone());
    let cell = view();
    let cell = if vertical {
        cell.w_full().h(px(theme::TARGET))
    } else {
        cell.h_full()
    };
    cell.on_press_down(move |press: &PressEvent| noted.set(press.page_position.x.0))
        .on_context_menu(move |menu: &ContextMenuEvent| {
            open_menu(
                &context_tray,
                &context_item,
                menus,
                display,
                width,
                menu.page_position.x.0,
            )
        })
        .on_long_press(move |press: &PressEvent| {
            open_menu(
                &long_tray,
                &long_item,
                menus,
                display,
                width,
                press.page_position.x.0,
            )
        })
        .child(
            bar_button()
                .colors(colors)
                .accessibility_label(label)
                .on_press(move || {
                    if press_item.item_is_menu {
                        open_menu(
                            &press_tray,
                            &press_item,
                            menus,
                            display,
                            width,
                            tapped.get_untracked(),
                        );
                    } else {
                        press_tray.activate(
                            &press_item.address,
                            placed.get_untracked() as i32,
                            (theme::HEIGHT / 2.0) as i32,
                        );
                    }
                })
                .child(shown),
        )
        .into_element()
}

/// Shows `item`'s menu from `at`, after asking the item to prepare it
/// (the layout may still change); an item without one is activated.
pub(crate) fn open_menu(
    tray: &Tray,
    item: &TrayItem,
    menus: Menus,
    display: usize,
    width: f32,
    at: f32,
) {
    let Some((path, _)) = &item.menu else {
        tray.activate(&item.address, at as i32, (theme::HEIGHT / 2.0) as i32);
        return;
    };
    tray.about_to_show(&item.address, path, 0);
    let x = at.min(width - MENU_WIDTH - 8.0).max(8.0);
    menus.set(Some(Open {
        address: item.address.clone(),
        x,
        display,
    }));
}

/// The item's icon: its pixels, a theme's file, or its initial when it
/// has neither.
fn icon(item: &TrayItem, colors: Palette) -> AnyElement {
    let size = nsh_core::geometry::size(px(ICON), px(ICON));
    match &item.icon {
        IconSource::Pixels(icon) => image(
            nsh_core::element::ImageSrc::rgba(icon.width, icon.height, icon.rgba.clone())
                .size(size),
        )
        .into_element(),
        IconSource::Name {
            path: Some(path), ..
        } => {
            image(nsh_core::element::ImageSrc::from(path.to_string_lossy().into_owned()).size(size))
                .into_element()
        }
        _ => {
            let name = match &item.icon {
                IconSource::Name { name, .. } => name.clone(),
                _ => item.title.clone().unwrap_or_else(|| item.id.clone()),
            };
            let initial: String = name
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_default();
            ui::text::label(initial, colors.text).into_element()
        }
    }
}

/// The menu window of screen `index`: the whole screen, clear except the
/// panel, so a press anywhere else closes the menu. It is a layer of the
/// overlay level, over the strip. It opens with the screen's size: a
/// layer window opened late keeps the size it first commits with. The
/// panel sits a strip's height from the edge the strip lies on (`side`):
/// above a strip at the bottom, under one at the top; along a vertical
/// edge it stays at the bottom, where there is room, at the strip's end
/// of the screen.
pub(crate) fn menu_window(
    tray: Tray,
    menus: Menus,
    display: &Display,
    index: usize,
    side: Signal<Side>,
    palette: &Palette,
) -> AnyElement {
    let colors = *palette;
    let width = display.bounds.size.width.0;
    let height = display.bounds.size.height.0;
    let (opened, placed) = (menus, menus);
    let items_tray = tray;
    nsh_core::element::desktop::window()
        .id(format!("menu-{index}"))
        .kind(WindowKind::Panel)
        .display(display.id)
        .default_size(nsh_core::geometry::size(px(width), px(height)))
        .attributes(menu_layer())
        .open(move || opened.get().is_some_and(|open| open.display == index))
        .content(move || {
            let items_tray = items_tray.clone();
            let scrim_menus = menus;
            view()
                .w_full()
                .h_full()
                .pointer_events(PointerEvents::BoxNone)
                .child(crate::ui::scrim::dismiss(
                    side.get(),
                    (width, height),
                    None,
                    move || scrim_menus.set(None),
                ))
                .child(dynamic(move || {
                    let x = placed.get().map(|open| open.x).unwrap_or(0.0);
                    let panel = view().absolute().child(panel(&items_tray, menus, colors));
                    Some(match side.get() {
                        Side::Top => panel.top(px(theme::HEIGHT)).left(px(x)),
                        Side::Right => panel.bottom(px(theme::HEIGHT)).right(px(theme::HEIGHT)),
                        _ => panel.bottom(px(theme::HEIGHT)).left(px(x)),
                    })
                }))
        })
        .into_element()
}

/// The menu's panel: the rows of the open menu, in the order its item
/// gave them, and nothing while no menu is open.
pub(crate) fn panel(tray: &Tray, menus: Menus, colors: Palette) -> AnyElement {
    let items_tray = tray.clone();
    let listed = menus;
    let rows_menus = menus;
    view()
        .child(dynamic(move || {
            let open = listed.get()?;
            let (path, menu) = items_tray
                .items()
                .get()
                .into_iter()
                .find(|item| item.address == open.address)?
                .menu?;
            let (address, path) = (open.address.clone(), path.clone());
            let rows: Vec<AnyElement> = menu
                .entries
                .iter()
                .map(|entry| row(&address, &path, entry, &items_tray, rows_menus, colors))
                .collect();
            Some(
                view()
                    .w(px(MENU_WIDTH))
                    .flex_col()
                    .p(px(MENU_PADDING))
                    .rounded(px(theme::RADIUS))
                    .bg(colors.surface)
                    .border_1()
                    .border_color(colors.border)
                    .shadow_lg()
                    .children(rows),
            )
        }))
        .into_element()
}

/// The attributes of a menu window: the whole screen at the overlay
/// level, keeping no room and taking no keyboard. The window takes the
/// pointer only over its views: its cards ride above the strip, and a
/// window that took the whole screen would keep the strip's clicks from
/// reaching it for as long as a card stands.
pub(crate) fn menu_layer() -> WindowAttributes {
    let mut attributes = crate::shell::layer(WindowAnchor::All);
    attributes.level = Some(WindowLevel::AboveDock);
    attributes.pointer_events = Some(WindowPointerEvents::BoxNone);
    attributes
}

/// A row of the menu: nothing for a hidden one, a hairline for a
/// separator, a line with its mark (and its children under it)
/// otherwise. A press tells the item, then closes the menu.
fn row(
    address: &str,
    path: &str,
    entry: &Entry,
    tray: &Tray,
    menus: Menus,
    colors: Palette,
) -> AnyElement {
    if entry.hidden {
        return view().into_element();
    }
    if entry.separator {
        return view()
            .h(px(theme::SEPARATOR))
            .my(px(4.0))
            .bg(colors.separator)
            .into_element();
    }
    let entry = entry.clone();
    let mark = match (entry.toggle, entry.checked) {
        (Toggle::Checkmark, Some(true)) => CHECK,
        (Toggle::Radio, Some(true)) => DOT,
        _ => " ",
    };
    let children: Vec<AnyElement> = entry
        .children
        .iter()
        .map(|child| row(address, path, child, tray, menus, colors))
        .collect();
    let (tray, address, path) = (tray.clone(), address.to_owned(), path.to_owned());
    view()
        .w_full()
        .flex_col()
        .child(
            view()
                .w_full()
                .h(px(ROW))
                .px(px(theme::INSET))
                .rounded(px(theme::RADIUS))
                .flex_row()
                .items_center()
                .opacity(if entry.disabled { 0.4 } else { 1.0 })
                .hover(|s| s.bg(colors.hover))
                // A menu row moves with the keys: its focus must show,
                // as the bar's buttons' does.
                .focus_visible(|s| s.border_1().border_color(colors.focus))
                .on_press(move || {
                    if entry.disabled {
                        return;
                    }
                    tray.menu_event(&address, &path, entry.id);
                    menus.set(None);
                })
                .child(ui::text::label(mark, colors.muted))
                .child(view().w(px(theme::GAP)))
                .child(view().flex_1().min_w(px(0.0)).child(ui::text::ellipsis(
                    entry.label.clone().unwrap_or_default(),
                    colors.text,
                )))
                .when(!entry.children.is_empty(), |line| {
                    line.child(ui::text::label(ARROW, colors.muted))
                }),
        )
        .when(!children.is_empty(), |column| {
            column.child(view().pl(px(16.0)).flex_col().children(children))
        })
        .into_element()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use nsh_testing::Headless;
    use nsh_tray::testing::FakeItem;

    use super::*;

    const WAIT: Duration = Duration::from_secs(10);

    #[component]
    fn Probe() -> impl IntoElement {
        let service = Tray::connect().expect("the tray");
        let (row_tray, panel_tray, open_tray) = (service.clone(), service.clone(), service);
        let menus = crate::modules::menus();
        let opener = menus;
        view()
            .flex_col()
            .child(tray(row_tray, menus, 0, 1000.0, false, &Palette::default()))
            .child(panel(&panel_tray, menus, Palette::default()))
            .child(view().child(text("Show")).on_press(move || {
                let item = open_tray.items().get().into_iter().next().expect("an item");
                open_menu(&open_tray, &item, opener, 0, 1000.0, 500.0);
            }))
    }

    #[test]
    fn the_strip_shows_the_items_and_their_menus() {
        let fake = FakeItem::start("fake");
        // SAFETY: this is the test binary's one writer of the variable; the
        // other services' tests hand their fakes' addresses over directly.
        unsafe { std::env::set_var("DBUS_SESSION_BUS_ADDRESS", fake.address()) };
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            Probe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        app.wait_for_within("Fake", WAIT).unwrap();

        app.press("Show").unwrap();
        for line in ["Open", "Line", "More", "Deep"] {
            app.wait_for_within(line, WAIT).unwrap();
        }
        app.press("Line").unwrap();
        heard(&fake, "event 7 clicked");
        app.wait_for_gone("Open", WAIT).unwrap();

        app.press("Fake").unwrap();
        let started = Instant::now();
        while !fake
            .calls()
            .iter()
            .any(|call| call.starts_with("activate "))
        {
            assert!(
                started.elapsed() < WAIT,
                "the item was not activated: {:?}",
                fake.calls()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            fake.calls().contains(&"about to show 0".to_owned()),
            "{:?}",
            fake.calls()
        );

        drop(app);
    }

    /// Waits until the fake recorded `call`.
    fn heard(fake: &FakeItem, call: &str) {
        let started = Instant::now();
        while !fake.calls().iter().any(|heard| heard == call) {
            assert!(
                started.elapsed() < WAIT,
                "not heard: {call}; {:?}",
                fake.calls()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
