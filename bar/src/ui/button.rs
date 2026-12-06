//! The strip's control.

use nsh_core::prelude::*;

use super::{theme, theme::Palette};

/// The props of [`bar_button`].
#[derive(Debug, Clone, PartialEq, Props)]
pub(crate) struct BarButtonProps {
    /// The current one (a tab): screen readers say so, and the row shows it.
    #[prop(default)]
    pub(crate) selected: Prop<bool>,
    /// No presses, dimmed.
    #[prop(default)]
    pub(crate) disabled: Prop<bool>,
    /// In a strip along a vertical edge: the control fills the strip's
    /// width and is a target tall instead.
    #[prop(default)]
    pub(crate) vertical: Prop<bool>,
    /// What it is to screen readers, when its content is not enough.
    pub(crate) accessibility_label: Prop<Option<SharedString>>,
    /// The palette the control paints itself by.
    pub(crate) colors: Prop<Palette>,
    /// Its content.
    pub(crate) children: Children,
}

/// What a [`bar_button`] reports.
#[derive(Debug, Clone, PartialEq, Event)]
pub(crate) enum BarButtonEvent {
    /// It was pressed.
    Press,
}

/// A control of the strip: `nsh_base`'s button filling the strip's
/// height, at least a target wide, with the strip's washes under the
/// pointer and a press, and a ring for the keyboard. The row paints what
/// is selected.
#[component]
pub(crate) fn BarButton(props: BarButtonProps, cx: Scope<BarButtonEvent>) -> impl IntoElement {
    let scale = animated_value(1.0);
    // The pointer's wash listens for itself: a `hover:` style's
    // tracking belongs to a view's classes, and a builder refinement
    // alone is nothing the platform's hover ever hears. The wash sits
    // under the label, and a hover it hears is what a tooltip's
    // trigger needs too.
    let hovered = signal(false);
    let (wash, enter, leave) = (hovered, hovered, hovered);
    let colors = props.colors.get();
    let button = nsh_base::button()
        .disabled(props.disabled)
        .selected(props.selected)
        .accessibility_label(props.accessibility_label)
        .role(Some(AccessibilityRole::Tab));
    let button = if props.vertical.get() {
        button.w_full().h(px(theme::TARGET))
    } else {
        button
            .h_full()
            .min_w(px(theme::TARGET))
            .px(px(theme::INSET))
    };
    button
        .rounded(px(theme::RADIUS))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(theme::GAP))
        .transition_colors()
        .duration(theme::motion::INSTANT.duration_ms)
        .active(move |s| s.bg(colors.active))
        .focus_visible(move |s| s.border_1().border_color(colors.focus))
        .disabled_style(|s| s.opacity(0.4))
        .bind_scale(&scale)
        .on_press(move || cx.emit(BarButtonEvent::Press))
        .on_press_down(move || {
            scale.spring(0.97, theme::motion::PRESS);
        })
        .on_press_up(move || {
            scale.spring(1.0, theme::motion::PRESS);
        })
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
        .child(props.children)
        .on_mouse_enter(move |_: &MouseEvent| enter.set(true))
        .on_mouse_leave(move |_: &MouseEvent| leave.set(false))
        .into_element()
}
