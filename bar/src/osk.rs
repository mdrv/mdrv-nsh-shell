//! The on-screen keyboard: a window of its own above the strip, with the
//! layout's keys. The keys reach the apps through the compositor's virtual
//! keyboard ([`Osk`]); the strip's button and `mdrv-bar osk` show it and
//! hide it.

use nsh_core::{
    desktop::{Display, WindowAnchor, WindowAttributes, WindowExclusiveZone, WindowKind},
    element::{AnyElement, SharedString, desktop::window as window_el},
    prelude::*,
};
use nsh_osk::{Action, Key, Kind, Layout, Osk, Output, Page};

use crate::shell::Side;
use crate::ui::{key_button, theme};

/// The keyboard's window on `display`'s screen, over the strip's layer,
/// taking room (`exclusiveZone: auto`) so the windows above it move up. It
/// sits the strip's height above the bottom edge while the strip is shown
/// there (`bar`), and on the edge otherwise. It opens with the screen's
/// width and the keyboard's height: a layer window opened late keeps the
/// size it opens with. Its surface is `opacity` see-through.
pub(crate) fn window(
    osk: Osk,
    display: &Display,
    index: usize,
    strip: Signal<bool>,
    bar: Signal<Side>,
    opacity: Signal<f32>,
) -> AnyElement {
    let (opened, laid) = (osk.clone(), osk.clone());
    let width = display.bounds.size.width.0;
    let height = height(osk.layout());
    window_el()
        .id(format!("osk-{index}"))
        .kind(WindowKind::Panel)
        .display(display.id)
        .default_size(size(px(width), px(height)))
        .attributes(move || layer(strip.get(), bar.get()))
        .open(move || opened.shown().get())
        .content(move || surface(laid.clone(), opacity))
        .into_element()
}

/// The keyboard's height: the rows of its taller page, with the gaps
/// between them and the padding around them.
pub(crate) fn height(layout: &Layout) -> f32 {
    let rows = layout
        .rows(Page::Letters)
        .len()
        .max(layout.rows(Page::Symbols).len()) as f32;
    rows * (theme::osk::ROW + theme::osk::GAP) + theme::osk::GAP
}

/// The keyboard's layer: the bottom edge, room taken (`exclusiveZone:
/// auto`, which the compositor makes the keyboard's height plus the gap
/// under it), no keyboard of its own, at the strip's level (the top layer:
/// over the windows, where the compositor honors the room a surface takes).
/// The strip lies on the bottom edge (`bar`) or it does not: the keyboard
/// keeps room under itself for it only there.
fn layer(strip_shown: bool, bar: Side) -> WindowAttributes {
    let mut attributes = crate::shell::layer(WindowAnchor::FullBottom);
    attributes.screen_margin = Some(Some(size(
        px(0.0),
        px(if strip_shown && bar == Side::Bottom {
            theme::HEIGHT
        } else {
            0.0
        }),
    )));
    attributes.exclusive_zone = Some(WindowExclusiveZone::Auto);
    attributes
}

/// The keys of the page the keyboard shows, in rows that fill the width,
/// on a surface `opacity` see-through.
pub(crate) fn surface(osk: Osk, opacity: Signal<f32>) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .bg(move || theme::surface(opacity.get()))
        .p(px(theme::osk::GAP))
        .gap(px(theme::osk::GAP))
        .select_none()
        .child(dynamic(move || {
            let page = osk.page().get();
            let shift = osk.shift().get();
            view()
                .flex_col()
                .items_stretch()
                .gap(px(theme::osk::GAP))
                .children(
                    osk.layout()
                        .rows(page)
                        .iter()
                        .map(|row| row_of(row, shift, &osk)),
                )
        }))
}

/// A row of keys: each takes its units of the row's width.
fn row_of(row: &[Key], shift: bool, osk: &Osk) -> AnyElement {
    view()
        .flex_row()
        .items_stretch()
        .gap(px(theme::osk::GAP))
        .children(row.iter().map(|key| key_of(key, shift, osk)))
        .into_element()
}

/// A key of the layout, or the gap that centers a shorter row. A touch
/// going down types the key; going up ends what it held.
fn key_of(key: &Key, shift: bool, osk: &Osk) -> AnyElement {
    if key.output == Output::None {
        return view()
            .flex_grow(key.units)
            .flex_shrink_0()
            .min_w(px(0.0))
            .into_element();
    }
    let (units, output, named) = (key.units, key.output, named(key.output));
    let (down, up) = (osk.clone(), osk.clone());
    key_button()
        .label(label(key, shift))
        .units(units)
        .action(key.kind == Kind::Action)
        .lit(output == Output::Action(Action::Shift) && shift)
        .accessibility_label(named)
        .on_down(move || down.press(output))
        .on_up(move || up.release())
        .into_element()
}

/// What a key shows: a letter in its latched case, the space bar by its
/// name, an action by its glyph.
fn label(key: &Key, shift: bool) -> SharedString {
    match key.output {
        Output::Char(' ') => "space".to_owned(),
        Output::Char(character) if shift && character.is_ascii_alphabetic() => {
            character.to_ascii_uppercase().to_string()
        }
        Output::Char(_) => key.label.clone(),
        Output::None => String::new(),
        Output::Action(action) => match action {
            Action::Shift => "\u{21e7}".to_owned(),
            Action::Backspace => "\u{232b}".to_owned(),
            Action::Enter => "\u{23ce}".to_owned(),
            Action::Symbols | Action::Letters => action.label().to_owned(),
            Action::Hide => "\u{25be}".to_owned(),
        },
    }
    .into()
}

/// What a key is called, for screen readers: an action by its word, a
/// character by itself.
fn named(output: Output) -> Option<SharedString> {
    match output {
        Output::Action(action) => Some(
            match action {
                Action::Shift => "Shift",
                Action::Backspace => "Backspace",
                Action::Enter => "Enter",
                Action::Symbols => "Symbols",
                Action::Letters => "Letters",
                Action::Hide => "Hide the keyboard",
            }
            .to_owned()
            .into(),
        ),
        Output::Char(' ') => Some("space".to_owned().into()),
        Output::Char(character) => Some(character.to_string().into()),
        Output::None => None,
    }
}

#[cfg(all(test, feature = "testing"))]
mod tests {
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::Duration;

    use nsh_core::{element::AnyElement, prelude::*};
    use nsh_osk::testing::{over, recording};
    use nsh_osk::{Event, Keymap, Layout, Output};
    use nsh_testing::Headless;

    use super::surface;
    use crate::modules::keyboard;

    const WAIT: Duration = Duration::from_secs(10);

    type Heard = Arc<Mutex<Vec<Event>>>;

    static HEARD: OnceLock<Heard> = OnceLock::new();

    /// The strip's keyboard button and the keyboard's keys, as the bar
    /// composes them, over a wire the test reads.
    #[component]
    fn Probe() -> impl IntoElement {
        let (wire, heard) = recording();
        let _ = HEARD.set(Arc::clone(&heard));
        let osk = over(Box::new(wire));
        let keys = osk.clone();
        let opacity = signal(1.0_f32);
        view()
            .flex_col()
            .child(keyboard::toggle(osk, false))
            .child(dynamic(move || {
                let osk = keys.clone();
                osk.shown()
                    .get()
                    .then(|| surface(osk, opacity))
                    .map(|keys| keys.into_element())
                    .unwrap_or_else(|| view().into_element()) as AnyElement
            }))
    }

    fn heard() -> Vec<Event> {
        HEARD
            .get()
            .unwrap()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    #[test]
    fn the_strip_s_button_shows_the_keys_a_touch_on_one_types_and_the_hide_key_hides() {
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            Probe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        assert!(!app.shows("q"), "the keyboard starts hidden");
        app.press("\u{f11c}").unwrap();
        app.wait_for_within("q", WAIT).unwrap();
        assert!(app.shows("\u{232b}"), "the backspace is drawn");
        app.press("q").unwrap();
        let q = Keymap::new(&Layout::default())
            .unwrap()
            .code(&Output::Char('q'))
            .unwrap()
            .raw();
        let typed = vec![
            Event::Key {
                code: q,
                down: true,
            },
            Event::Key {
                code: q,
                down: false,
            },
        ];
        assert_eq!(heard(), typed);
        app.press("\u{25be}").unwrap();
        app.wait_for_gone("q", WAIT).unwrap();
        assert_eq!(heard(), typed, "the hide key types nothing");
        app.press("\u{f11c}").unwrap();
        app.wait_for_within("q", WAIT).unwrap();
        app.press("\u{f11c}").unwrap();
        app.wait_for_gone("q", WAIT).unwrap();
    }
}
