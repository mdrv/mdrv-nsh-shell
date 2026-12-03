//! The way to show the on-screen keyboard from the strip.

use nsh_base::tooltip;
use nsh_core::{
    element::{AnyElement, SharedString},
    prelude::*,
};
use nsh_osk::Osk;

use super::ui::{self, bar_button, theme};

/// A keyboard, in the Nerd Font.
const KEYBOARD: &str = "\u{f11c}";

/// The strip's keyboard button: it shows the keyboard, or hides it when it
/// is shown (then it is the selected one, as a workspace is). Without a
/// keyboard to show (no compositor that types for it) there is no button.
pub(crate) fn toggle(osk: Osk, vertical: bool) -> AnyElement {
    let (pressed, named) = (osk.clone(), osk.clone());
    bar_button()
        .vertical(vertical)
        .accessibility_label(move || {
            Some(SharedString::from(if named.shown().get_untracked() {
                "Hide the keyboard"
            } else {
                "Show the keyboard"
            }))
        })
        .selected(move || pressed.shown().get())
        .tooltip(tooltip().child(ui::text::tip("Keyboard")))
        .on_press(move || osk.toggle())
        .child(ui::text::icon(KEYBOARD, theme::colors::TEXT))
        .into_element()
}
