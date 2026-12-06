//! The active player's track, and the press that toggles it.

use nsh_core::{element::AnyElement, prelude::*};
use nsh_mpris::{Mpris, Playback};

use super::ui::{self, bar_button, theme};
use crate::ui::theme::Palette;

/// How wide the track's line grows before it is cut, as the QuickShell
/// bar's did.
const TRACK_WIDTH: f32 = 280.0;

/// Play and pause, as the strip's Nerd Font draws them (emoji would
/// not color as the strip's text does).
const PLAY: &str = "\u{f04b}";
const PAUSE: &str = "\u{f04c}";

/// The media button: the active player's track when it has one, and
/// nothing when no player is on the bus or the track has no name.
pub(crate) fn media(mpris: Mpris, palette: &Palette) -> AnyElement {
    let active = mpris.active_player();
    let colors = *palette;
    dynamic(move || {
        let player = active.get()?;
        let track = SharedString::from(player.track_label()?);
        let name = SharedString::from(player.name.clone());
        let playing = player.playback == Playback::Playing;
        let says = format!("{}: {track}", if playing { "Pause" } else { "Play" });
        let toggle = mpris.clone();
        Some(
            bar_button()
                .colors(colors)
                .accessibility_label(SharedString::from(says))
                .on_press(move || {
                    let toggle = toggle.clone();
                    let name = name.clone();
                    spawn(async move {
                        if let Err(error) = toggle.play_pause(&name).await {
                            log::warn!("MPRIS: {error}");
                        }
                    });
                })
                .child(ui::text::label(
                    if playing { PLAY } else { PAUSE },
                    colors.text,
                ))
                .child(
                    view()
                        .ml(px(theme::GAP))
                        .max_w(px(TRACK_WIDTH))
                        .child(ui::text::ellipsis(track, colors.text)),
                ),
        )
    })
    .into_element()
}

#[cfg(test)]
mod tests {
    use std::{
        sync::OnceLock,
        time::{Duration, Instant},
    };

    use nsh_testing::Headless;

    use super::*;

    static ADDRESS: OnceLock<String> = OnceLock::new();
    const WAIT: Duration = Duration::from_secs(10);

    #[component]
    fn Probe() -> impl IntoElement {
        let mpris = Mpris::to(ADDRESS.get().unwrap()).unwrap();
        view().flex().child(media(mpris, &Palette::default()))
    }

    #[test]
    fn the_button_shows_the_track_and_toggles_the_player() {
        let fake = nsh_mpris::testing::FakePlayer::start("fake").unwrap();
        ADDRESS.set(fake.address.clone()).unwrap();
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            Probe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        app.wait_for_within("Pause: Nobody - Song", WAIT).unwrap();

        app.press("Pause: Nobody - Song").unwrap();
        let started = Instant::now();
        while fake.calls().is_empty() {
            assert!(started.elapsed() < WAIT, "the player heard nothing");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(fake.calls(), ["PlayPause"]);
        app.wait_for_within("Play: Nobody - Song", WAIT).unwrap();

        drop(app);
    }
}
