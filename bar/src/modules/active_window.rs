//! The active window's title, centered on the screen whatever the groups
//! at the ends weigh: it takes the middle half and no touch.

use nsh_core::{
    element::{AnyElement, SharedString, percentage},
    prelude::*,
};
use nsh_hyprland::Hyprland;

use super::ui;
use crate::ui::theme::Palette;

/// The active window's title (its class when it has none).
pub(crate) fn center(hypr: Option<Hyprland>, palette: &Palette) -> AnyElement {
    let title = hypr.map(|hypr| {
        computed(move || {
            hypr.active_window().with(|window| {
                window
                    .as_ref()
                    .filter(|window| window.mapped)
                    .map(|window| {
                        SharedString::from(if window.title.is_empty() {
                            window.class.clone()
                        } else {
                            window.title.clone()
                        })
                    })
                    .unwrap_or_default()
            })
        })
    });
    view()
        .absolute()
        .top(px(0.0))
        .bottom(px(0.0))
        .left(percentage(0.25))
        .w(percentage(0.5))
        .flex_row()
        .items_center()
        .justify_center()
        .child(match title {
            Some(title) => ui::text::centered_ellipsis(title, palette.muted),
            None => ui::text::centered_ellipsis(SharedString::from(""), palette.muted),
        })
        .into_element()
}

#[cfg(test)]
mod tests {
    use std::{
        path::PathBuf,
        sync::Mutex,
        time::{Duration, Instant},
    };

    use nsh_hyprland::testing::Compositor;
    use nsh_testing::Headless;

    use super::*;

    /// The sockets' directory the probe reads at its mount. A mutex, not
    /// a `OnceLock`: two fake compositors each hand their own over.
    static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
    /// One fake compositor at a time: whichever test holds this also
    /// owns the directory above while its app mounts.
    static SOLO: Mutex<()> = Mutex::new(());
    const WAIT: Duration = Duration::from_secs(10);

    #[component]
    fn Probe() -> impl IntoElement {
        let dir = DIR.lock().unwrap().clone().unwrap();
        let sockets = nsh_hyprland::Sockets::in_dir(&dir);
        let hypr = Hyprland::to(sockets).unwrap();
        view()
            .relative()
            .w(px(360.0))
            .h(px(crate::ui::theme::HEIGHT))
            .flex_row()
            .child(center(Some(hypr), &Palette::default()))
    }

    #[test]
    fn the_center_shows_the_active_window_s_title() {
        let _solo = SOLO.lock().unwrap();
        let fake = Compositor::start(nsh_hyprland::testing::fixture);
        *DIR.lock().unwrap() = Some(fake.dir().to_path_buf());
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            Probe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        app.wait_for_within("one", WAIT).unwrap();
    }

    /// The bounds of the view that shows `text`. The compositor's answer
    /// lands a frame or more after the first render, so this waits for it,
    /// as `wait_for_within` does for what a probe shows.
    fn bounds_of(app: &Headless, text: &str) -> Bounds<Points> {
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(found) = app.screen().layout(text).unwrap() {
                return found.bounds;
            }
            assert!(
                Instant::now() < deadline,
                "{text:?} is missing from the screen"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_very_long_title_stays_inside_the_middle_half() {
        let _solo = SOLO.lock().unwrap();
        // A tab's title that goes on and on, the shape the strip used to
        // jumble around.
        let long = format!(
            "{} the thread — every model ranked, and still it goes on",
            "word ".repeat(40),
        );
        let asked = long.clone();
        let fake = Compositor::start(move |command| match command {
            "j/activewindow" => format!(
                r#"{{"address": "0x1", "mapped": true, "class": "kitty", "title": "{asked}",
                     "workspace": {{"id": 1, "name": "1"}}, "monitor": 0}}"#,
            ),
            _ => nsh_hyprland::testing::fixture(command).to_owned(),
        });
        *DIR.lock().unwrap() = Some(fake.dir().to_path_buf());
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            Probe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        // The title's box: the middle half is 90..270 of the probe's 360.
        let bounds = bounds_of(&app, &long);
        assert!(
            bounds.size.width <= px(181.0),
            "the title's box is {:?} wide, wider than the middle half's 180",
            bounds.size.width
        );
        assert!(
            bounds.origin.x >= px(89.0),
            "the title starts at x={:?}, left of the middle half's 90",
            bounds.origin.x
        );
    }
}
