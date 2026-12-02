//! The emoji picker: a layer window over the strip whose grid of the
//! emoji types what it is picked for, and the strip's button for it.

use nsh_base::{EmojiPickerEvent, EmojiSkinTone, emoji_picker};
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
use crate::config::Locale;

/// How far the panel keeps from the screen's end.
const INSET: f32 = 80.0;

/// The panel: wide enough for nine emoji to a row, tall enough for the
/// search and a few groups of them.
const WIDTH: f32 = 660.0;
const HEIGHT: f32 = 480.0;

/// The emoji button's glyph, in the Nerd Font.
const EMOJI: &str = "\u{f118}";

/// The strip's emoji button: a press opens the picker over this screen,
/// another closes it.
pub(crate) fn toggle(shown: Signal<Option<usize>>, vertical: bool, on_screen: usize) -> AnyElement {
    let open = shown;
    bar_button()
        .vertical(vertical)
        .selected(move || open.get() == Some(on_screen))
        .accessibility_label("Emoji")
        .on_press(move || {
            if open.get() == Some(on_screen) {
                open.set(None);
            } else {
                open.set(Some(on_screen));
            }
        })
        .child(ui::text::label(EMOJI, theme::colors::TEXT))
        .into_element()
}

/// The picker's layer window: the shape the tray's menu proved, opened
/// only while shown. A pick types the emoji through the keyboard's wire,
/// whatever window holds the focus.
pub(crate) fn picker_window(
    shown: Signal<Option<usize>>,
    osk: Osk,
    display: &Display,
    index: usize,
    side: Signal<Side>,
    locale: Signal<Locale>,
    recent: Signal<Vec<SharedString>>,
) -> AnyElement {
    let opened = shown;
    let width = display.bounds.size.width.0;
    let height = display.bounds.size.height.0;
    window_el()
        .id(format!("emoji-{index}"))
        .kind(WindowKind::Panel)
        .display(display.id)
        .default_size(size(px(width), px(height)))
        .attributes(crate::modules::tray::menu_layer())
        .open(move || opened.get() == Some(index))
        .content(move || panel(shown, osk.clone(), side.get(), locale.get(), recent))
        .into_element()
}

/// What the window shows: a scrim that closes it, and the card with the
/// picker beside the strip's edge.
fn panel(
    shown: Signal<Option<usize>>,
    osk: Osk,
    side: Side,
    locale: Locale,
    recent: Signal<Vec<SharedString>>,
) -> impl IntoElement {
    let close = shown;
    view()
        .w_full()
        .h_full()
        .child(view().w_full().h_full().on_press(move || close.set(None)))
        .child(dynamic(move || {
            let mut card = view()
                .absolute()
                .w(px(WIDTH))
                .h(px(HEIGHT))
                .flex_col()
                .p(px(theme::GAP))
                .rounded(px(theme::RADIUS))
                .bg(theme::colors::SURFACE)
                .border_1()
                .border_color(theme::colors::BORDER)
                .shadow_lg();
            card = match side {
                Side::Top => card.top(px(theme::HEIGHT)).right(px(INSET)),
                Side::Left => card.left(px(theme::HEIGHT)).bottom(px(INSET)),
                Side::Right => card.right(px(theme::HEIGHT)).bottom(px(INSET)),
                Side::Bottom => card.bottom(px(theme::HEIGHT)).right(px(INSET)),
            };
            card.child(picker(osk.clone(), locale, recent))
                .into_element()
        }))
}

/// The picker itself: the app's recent emoji lead, a pick types the emoji
/// and keeps its plain form as a recent one, Escape closes.
fn picker(osk: Osk, locale: Locale, recent: Signal<Vec<SharedString>>) -> impl IntoElement {
    let (wire, recents, cancel) = (osk, recent, recent);
    emoji_picker()
        .recent(recent.get())
        .skin_tone(EmojiSkinTone::None)
        .columns(9)
        .placeholder(SharedString::from(if matches!(locale, Locale::Id) {
            "Cari emoji…"
        } else {
            "Search emoji…"
        }))
        .on_select(move |event: &EmojiPickerEvent| {
            if let EmojiPickerEvent::Select(emoji, base, _tone, _label) = event {
                wire.type_text(emoji);
                recents.update(|recent| {
                    recent.retain(|kept| kept != base);
                    recent.insert(0, base.clone());
                    recent.truncate(24);
                });
            }
        })
        .on_cancel(move || cancel.set(Vec::new()))
        .item_class("size-9")
        .w_full()
        .flex_1()
}
