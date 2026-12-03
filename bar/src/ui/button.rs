//! The strip's control.

use nsh_core::prelude::*;

use super::theme;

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
        .hover(|s| s.bg(theme::colors::HOVER))
        .active(|s| s.bg(theme::colors::ACTIVE))
        .focus_visible(|s| s.border_1().border_color(theme::colors::FOCUS))
        .disabled_style(|s| s.opacity(0.4))
        .bind_scale(&scale)
        .on_press(move || cx.emit(BarButtonEvent::Press))
        .on_press_down(move || {
            scale.spring(0.97, theme::motion::PRESS);
        })
        .on_press_up(move || {
            scale.spring(1.0, theme::motion::PRESS);
        })
        .child(props.children)
        .into_element()
}
