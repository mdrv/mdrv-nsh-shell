//! The active window's title, centered on the screen whatever the groups
//! at the ends weigh: it takes the middle half and no touch.

use nsh_core::{
    element::{AnyElement, SharedString, percentage},
    prelude::*,
};
use nsh_hyprland::Hyprland;

use super::ui::{self, theme};

/// The active window's title (its class when it has none).
pub(crate) fn center(hypr: Option<Hyprland>) -> AnyElement {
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
            Some(title) => ui::text::ellipsis(title, theme::colors::MUTED),
            None => ui::text::ellipsis(SharedString::from(""), theme::colors::MUTED),
        })
        .into_element()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::OnceLock;
    use std::time::Duration;

    use nsh_hyprland::testing::Compositor;
    use nsh_testing::Headless;

    use super::*;

    static DIR: OnceLock<PathBuf> = OnceLock::new();
    const WAIT: Duration = Duration::from_secs(10);

    #[component]
    fn Probe() -> impl IntoElement {
        let sockets = nsh_hyprland::Sockets::in_dir(DIR.get().unwrap());
        let hypr = Hyprland::to(sockets).unwrap();
        view()
            .relative()
            .w(px(360.0))
            .h(px(theme::HEIGHT))
            .flex_row()
            .child(center(Some(hypr)))
    }

    #[test]
    fn the_center_shows_the_active_window_s_title() {
        let fake = Compositor::start(nsh_hyprland::testing::fixture);
        DIR.set(fake.dir().to_path_buf()).unwrap();
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            Probe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        app.wait_for_within("one", WAIT).unwrap();
    }
}
