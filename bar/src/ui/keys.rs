//! A key of the on-screen keyboard.

use nsh_core::prelude::*;

use super::{theme, theme::Palette};

/// The props of [`key_button`].
#[derive(Debug, Clone, PartialEq, Props)]
pub(crate) struct KeyButtonProps {
    /// What the key shows.
    pub(crate) label: Prop<SharedString>,
    /// The key's width in keys.
    #[prop(default = 1.0)]
    pub(crate) units: Prop<f32>,
    /// The key does something (shift, backspace, enter): it stands out.
    #[prop(default)]
    pub(crate) action: Prop<bool>,
    /// The key is on (a latched shift).
    #[prop(default)]
    pub(crate) lit: Prop<bool>,
    /// What it is to screen readers, when its label is a glyph.
    pub(crate) accessibility_label: Prop<Option<SharedString>>,
    /// The palette the key paints itself by.
    pub(crate) colors: Prop<Palette>,
}

/// What a [`key_button`] reports: the touch went down, and it went up.
#[derive(Debug, Clone, PartialEq, Event)]
pub(crate) enum KeyButtonEvent {
    /// The touch went down: the key types now.
    Down,
    /// The touch went up.
    Up,
}

/// A key of the keyboard: a row high and as wide as its units (`flexGrow`,
/// so the keys of a row share its width), `nsh_base`'s button with the
/// key's fill (an action's is lighter, a latched shift is the selection's),
/// a wash while pressed, and a ring for the keyboard. It reports the touch
/// going down and up separately, so a held key can repeat.
#[component]
pub(crate) fn KeyButton(props: KeyButtonProps, cx: Scope<KeyButtonEvent>) -> impl IntoElement {
    let (lit, action) = (props.lit, props.action);
    // The pointer's wash listens for itself: a `hover:` style's
    // tracking belongs to a view's classes, and a builder refinement
    // alone is nothing the platform's hover ever hears. The wash sits
    // between the fill and the label, so a latched shift keeps its
    // own color underneath.
    let hovered = signal(false);
    let (wash, enter, leave) = (hovered, hovered, hovered);
    let colors = props.colors.get();
    nsh_base::button()
        .accessibility_label(props.accessibility_label)
        .role(Some(AccessibilityRole::KeyboardKey))
        .h(px(theme::osk::ROW))
        .min_w(px(0.0))
        .flex_grow(props.units)
        .flex_shrink_0()
        .rounded(px(theme::RADIUS))
        .flex_row()
        .items_center()
        .justify_center()
        .bg(move || match (lit.get(), action.get()) {
            (true, _) => colors.selected,
            (false, true) => colors.key_action,
            _ => colors.key,
        })
        .transition_colors()
        .duration(theme::motion::INSTANT.duration_ms)
        .active(move |s| s.bg(colors.active))
        .focus_visible(move |s| s.border_1().border_color(colors.focus))
        .on_press_down(move || cx.emit(KeyButtonEvent::Down))
        .on_press_up(move || cx.emit(KeyButtonEvent::Up))
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .left(px(0.0))
                .rounded(px(theme::RADIUS))
                .bg(move || {
                    if wash.get() {
                        colors.hover
                    } else {
                        theme::colors::CLEAR
                    }
                })
                .into_element(),
        )
        .child(
            text(props.label)
                .font_family(theme::FONT)
                .text_size(px(theme::osk::TEXT))
                .font_weight(FontWeight::MEDIUM)
                .number_of_lines(1)
                .text_color(colors.text),
        )
        .on_mouse_enter(move |_: &MouseEvent| enter.set(true))
        .on_mouse_leave(move |_: &MouseEvent| leave.set(false))
        .into_element()
}
