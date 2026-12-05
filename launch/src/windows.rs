//! The windows' source: the compositor's windows, the last focused first
//! — what a window switcher is, with no script between the box and
//! `hyprctl`. A row is a window's title with its workspace and class as
//! the detail; picking it asks the compositor for the window's focus.

use std::rc::Rc;

use nsh_hyprland::{Client, Hyprland};

use crate::{
    config::Config,
    source::{Deed, Preview, Row, Source, matching},
};

/// The compositor's windows.
pub(crate) struct Windows {
    hypr: Rc<Hyprland>,
}

impl Windows {
    /// The source of a connected compositor.
    pub(crate) fn new(hypr: Rc<Hyprland>) -> Self {
        Self { hypr }
    }
}

impl Source for Windows {
    fn name(&self) -> &str {
        "windows"
    }

    fn prompt(&self, config: &Config) -> String {
        config.windows.prompt.clone()
    }

    fn rows(&self, query: &str) -> Vec<Row> {
        matching(
            query,
            listed(&self.hypr.clients().get())
                .into_iter()
                .map(row)
                .collect(),
        )
    }

    // The keys' first hold is the window before the one in front: the
    // first row is that one, and switching to it is nothing.
    fn opening_hold(&self) -> usize {
        let active = self.hypr.active_window().get_untracked();
        usize::from(active.is_some_and(|active| {
            listed(&self.hypr.clients().get_untracked())
                .first()
                .is_some_and(|first| first.address == active.address)
        }))
    }

    fn pick(&self, row: &Row, _config: &Config) -> bool {
        let Deed::Focus(address) = &row.deed else {
            return false;
        };
        // A window that went while the box was open needs no focus; the
        // box still closes.
        if !self
            .hypr
            .clients()
            .get_untracked()
            .iter()
            .any(|window| &window.address == address)
        {
            return true;
        }
        // The dispatch goes on a thread of its own: a task of the engine's
        // spawned under this listener is taken by the box's closing in the
        // same turn — it is never polled — and the window would keep its
        // place.
        self.hypr.focus_window_detached(address);
        true
    }
}

/// The windows a query lists: those the compositor maps, the last focused
/// first — a compositor that keeps no focus history: by workspace, then
/// title.
fn listed(all: &[Client]) -> Vec<&Client> {
    let mut windows: Vec<&Client> = all.iter().filter(|window| window.mapped).collect();
    windows.sort_by(|a, b| {
        history(a)
            .cmp(&history(b))
            .then_with(|| a.workspace.id.cmp(&b.workspace.id))
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    windows
}

/// The window's place in the compositor's focus history (`0` is the
/// window in front), last of all when it keeps none.
fn history(window: &Client) -> i64 {
    window.focus_history_id.unwrap_or(i64::MAX)
}

/// The window as a row: its title — its class when it has none — matched
/// by both and by the class it started with, with its workspace and class
/// as the detail.
fn row(window: &Client) -> Row {
    let class = if window.class.is_empty() {
        &window.initial_class
    } else {
        &window.class
    };
    let words = [
        window.title.as_str(),
        class.as_str(),
        window.initial_class.as_str(),
    ]
    .into_iter()
    .map(crate::source::clean)
    .find(|words| !words.is_empty())
    .unwrap_or_else(|| "[unnamed]".to_owned());
    Row::new(
        words,
        Some(format!("{} · {}", window.workspace.name, class)),
        &window.initial_class,
        Deed::Focus(window.address.clone()),
    )
    .with_preview(Preview::Icon(class.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::score;

    fn clients() -> Vec<Client> {
        serde_json::from_str(nsh_hyprland::testing::CLIENTS).unwrap()
    }

    #[test]
    fn the_mapped_windows_come_last_focused_first() {
        let mut all = clients();
        // 0x2 had the focus before 0x1: the history says so, the list
        // starts the other way around.
        all[0].focus_history_id = Some(0);
        all[1].focus_history_id = Some(1);
        let addresses: Vec<&str> = listed(&all)
            .iter()
            .map(|window| window.address.as_str())
            .collect();
        assert_eq!(
            addresses,
            ["0x1", "0x2"],
            "the window in front first, the unmapped one never"
        );
        // A compositor without a history: by workspace, then title.
        all[0].focus_history_id = None;
        all[1].focus_history_id = None;
        let addresses: Vec<&str> = listed(&all)
            .iter()
            .map(|window| window.address.as_str())
            .collect();
        assert_eq!(addresses, ["0x1", "0x2"]);
        all.swap(0, 1);
        let addresses: Vec<&str> = listed(&all)
            .iter()
            .map(|window| window.address.as_str())
            .collect();
        assert_eq!(
            addresses,
            ["0x1", "0x2"],
            "workspace 2 sorts after 1, whatever the answer's order"
        );
    }

    #[test]
    fn a_window_s_row_is_its_title_with_its_place_as_the_detail() {
        let all = clients();
        let row = row(&all[1]);
        assert_eq!(row.label, "two");
        assert_eq!(row.detail.as_deref(), Some("2 · firefox"));
        assert_eq!(row.deed, Deed::Focus("0x2".to_owned()));
        assert_eq!(
            score("firefox", &row.search).map(|rank| rank.grades),
            Some(1)
        );
    }

    #[test]
    fn a_window_without_a_title_says_its_class() {
        let mut all = clients();
        all[0].title = "  \u{200B}".to_owned();
        assert_eq!(row(&all[0]).label, "kitty");
        all[0].class = String::new();
        all[0].initial_class = "foot".to_owned();
        assert_eq!(row(&all[0]).label, "foot");
        assert_eq!(row(&all[0]).detail.as_deref(), Some("1 · foot"));
        all[0].initial_class = String::new();
        assert_eq!(row(&all[0]).label, "[unnamed]");
    }
}
