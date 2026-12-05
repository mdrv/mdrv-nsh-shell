//! The launcher's window and the box inside it. One layer-shell window,
//! tucked in a corner of the screen's first display: while it is open its
//! keyboard is `exclusive` — every key is the launcher's — and closed it
//! takes none at all.

use std::sync::Arc;

use nsh_core::{
    Color, Hsla, LineHeight, TextShadow,
    desktop::{
        Display, WindowAnchor, WindowAttributes, WindowExclusiveZone, WindowKind,
        WindowLayerKeyboard,
    },
    element::{AdaptiveColor, AnyElement, desktop::window as window_el, input},
    prelude::*,
};

use crate::{
    apps::Entry,
    config::{Config, Corner},
};

/// The corner's anchor, as the window model reads a corner.
pub(crate) fn anchor(corner: Corner) -> WindowAnchor {
    match corner {
        Corner::BottomRight => WindowAnchor::BottomRight,
        Corner::BottomLeft => WindowAnchor::BottomLeft,
        Corner::TopRight => WindowAnchor::TopRight,
        Corner::TopLeft => WindowAnchor::TopLeft,
    }
}

/// The launcher's window on `display`: attributes from the settings and
/// the open state, content from the box.
pub(crate) fn window(
    display: &Display,
    config: Signal<Arc<Config>>,
    open: Signal<bool>,
    query: Signal<String>,
    selected: Signal<usize>,
    entries: Memo<Vec<Entry>>,
) -> AnyElement {
    let id = format!("launch-{:?}", display.id);
    window_el()
        .id(id)
        .kind(WindowKind::Panel)
        .display(display.id)
        .attributes(move || attributes(&config.get(), open.get()))
        .open(move || open.get())
        .content(move || box_of(&config.get(), open, query, selected, entries))
        .into_element()
}

/// The window's layer-shell attributes: a panel in `corner`, `gap` from
/// the edges, over docks, and — the launcher's whole point — the
/// keyboard alone while it is open.
fn attributes(config: &Config, open: bool) -> WindowAttributes {
    let mut attributes = WindowAttributes::default();
    attributes.screen_anchor = Some(Some(anchor(config.corner)));
    attributes.screen_margin = Some(Some(size(px(config.gap), px(config.gap))));
    attributes.exclusive_zone = Some(WindowExclusiveZone::Ignore);
    attributes.layer_keyboard = Some(if open {
        WindowLayerKeyboard::Exclusive
    } else {
        WindowLayerKeyboard::None
    });
    attributes.transparent = Some(true);
    attributes
}

/// The box: the prompt and the query on a line, the matches under them,
/// each a plain row of text. Nothing else — the launcher is a run box.
fn box_of(
    config: &Config,
    open: Signal<bool>,
    query: Signal<String>,
    selected: Signal<usize>,
    entries: Memo<Vec<Entry>>,
) -> AnyElement {
    let config = Arc::new(config.clone());
    let rows = {
        let config = config.clone();
        let list = dynamic(move || {
            let shown = entries.get();
            let holding = selected.get().min(shown.len().saturating_sub(1));
            shown
                .iter()
                .take(config.max_rows)
                .enumerate()
                .map(|(at, entry)| row(&config, entry, at == holding))
                .collect::<Vec<_>>()
        });
        view().flex_col().child(list).into_element()
    };

    let field = {
        let submit = config.clone();
        input()
            .value(query)
            .on_change(move |word: &str| {
                query.set(word.to_owned());
                selected.set(0);
            })
            .on_submit(move |_: &str| accept(&submit, open, selected, entries))
            .font_family(config.font.clone())
            .text_size(px(config.font_size))
            .text_color(flat(config.text.color))
            .flex_1()
            .min_w(px(0.0))
            .into_element()
    };

    let prompt = line(&config.prompt, config.muted.color, &config);
    view()
        .w(px(config.width))
        .flex_col()
        .p(px(12.0))
        .gap(px(2.0))
        .rounded(px(6.0))
        .select_none()
        .bg(covered(config.background.color, config.background_opacity))
        .border(px(config.border_width))
        .border_color(flat(config.border.color))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(prompt)
                .child(field)
                .into_element(),
        )
        .child(rows)
        .into_element()
}

/// One row of matches: the application's name, plain text with the
/// shadow the settings give it. The row the keys hold gets the selection
/// wash and the accent.
fn row(config: &Config, entry: &Entry, holding: bool) -> AnyElement {
    let color = if holding {
        config.accent.color
    } else {
        config.text.color
    };
    view()
        .flex_row()
        .rounded(px(4.0))
        .px(px(8.0))
        .py(px(4.0))
        .bg(flat(if holding {
            config.selection.color
        } else {
            Color::TRANSPARENT
        }))
        .child(line(&entry.name, color, config))
        .into_element()
}

/// One line of the launcher's text: the settings' face, size, line and
/// shadow — the shadow (black, under white words) is what keeps the text
/// readable over any wallpaper.
fn line(content: &str, color: Color, config: &Config) -> AnyElement {
    let shadow = config.shadow;
    let mut ink = Hsla::from(config.shadow_color.color);
    ink.a *= shadow.opacity;
    text(content.to_owned())
        .font_family(config.font.clone())
        .text_size(px(config.font_size))
        .line_height(LineHeight::Multiple(config.line_height))
        .number_of_lines(1)
        .min_w(px(0.0))
        .truncate()
        .text_color(flat(color))
        .text_shadow([TextShadow {
            color: Color::from(ink),
            offset_x: px(shadow.offset),
            offset_y: px(shadow.offset),
            radius: px(shadow.blur),
        }])
        .into_element()
}

/// A settings color, the same on both sides of the theme: the launcher
/// does not follow light and dark.
fn flat(color: Color) -> AdaptiveColor {
    let same = Hsla::from(color);
    AdaptiveColor {
        light: same,
        dark: same,
    }
}

/// `color` at `opacity`: the box's own see-through.
fn covered(color: Color, opacity: f32) -> AdaptiveColor {
    let mut same = Hsla::from(color);
    same.a *= opacity;
    AdaptiveColor {
        light: same,
        dark: same,
    }
}

/// Runs the row the keys hold and puts the launcher away.
fn accept(config: &Config, open: Signal<bool>, selected: Signal<usize>, entries: Memo<Vec<Entry>>) {
    let shown = entries.get_untracked();
    if shown.is_empty() {
        return;
    }
    let entry = &shown[selected.get_untracked().min(shown.len() - 1)];
    if let Err(e) = crate::apps::run(entry, &config.terminal) {
        log::error!("running {}: {e}", entry.name);
        return;
    }
    open.set(false);
}
