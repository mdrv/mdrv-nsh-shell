//! The click-away scrim behind the bar's cards: the screen minus the
//! strip's band.

use nsh_core::{element::AdaptiveColor, prelude::*};

use super::theme;
use crate::shell::Side;

/// The scrim's box on a screen of `screen`: `(x, y, width, height)` in
/// points — the whole screen except the strip's band on `side`. The
/// cards' windows ride the overlay layer, above the strip, and a
/// full-screen pressable view would take the strip's clicks for as long
/// as the card stands; stopping at the band leaves the strip's buttons
/// reachable while a card is open.
fn box_of(side: Side, screen: (f32, f32)) -> (f32, f32, f32, f32) {
    match side {
        Side::Top => (0.0, theme::HEIGHT, screen.0, screen.1 - theme::HEIGHT),
        Side::Bottom => (0.0, 0.0, screen.0, screen.1 - theme::HEIGHT),
        Side::Left => (theme::HEIGHT, 0.0, screen.0 - theme::HEIGHT, screen.1),
        Side::Right => (0.0, 0.0, screen.0 - theme::HEIGHT, screen.1),
    }
}

/// The click-away scrim of a card window: a press here puts the card
/// away, and the strip keeps its own clicks. `wash` paints a two-percent
/// veil, since a first frame with nothing to paint never commits, and
/// the window would never map.
pub(crate) fn dismiss(
    side: Side,
    screen: (f32, f32),
    wash: Option<AdaptiveColor>,
    put_away: impl Fn() + 'static,
) -> AnyElement {
    let (_, _, w, h) = box_of(side, screen);
    let scrim = view().absolute().w(px(w)).h(px(h));
    let scrim = match wash {
        Some(color) => scrim.bg(color),
        None => scrim,
    };
    let scrim = scrim.on_press(put_away);
    match side {
        Side::Top => scrim.bottom(px(0.0)),
        Side::Bottom => scrim.top(px(0.0)),
        Side::Left => scrim.right(px(0.0)),
        Side::Right => scrim.left(px(0.0)),
    }
    .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scrim_stops_at_the_strip_s_band() {
        let screen = (1920.0, 1080.0);
        assert_eq!(box_of(Side::Bottom, screen), (0.0, 0.0, 1920.0, 1044.0));
        assert_eq!(box_of(Side::Top, screen), (0.0, 36.0, 1920.0, 1044.0));
        assert_eq!(box_of(Side::Left, screen), (36.0, 0.0, 1884.0, 1080.0));
        assert_eq!(box_of(Side::Right, screen), (0.0, 0.0, 1884.0, 1080.0));
    }
}
