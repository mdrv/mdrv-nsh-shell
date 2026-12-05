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

/// The room a row of words keeps from the box's edge — the list's rows
/// and the line being typed at end at the same line, so the box reads
/// as one column of words.
const ROW_PAD: f32 = 8.0;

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
    let config_now = config.get_untracked();
    window_el()
        .id(id)
        .kind(WindowKind::Panel)
        .display(display.id)
        // A fixed height: the compositor never resizes the surface when
        // the list grows or shrinks, so nothing on the screen shifts —
        // the rows grow downward toward a field that holds its place.
        .default_size(size(px(config_now.width), px(box_height(&config_now))))
        .attributes(move || attributes(&config.get(), open.get()))
        .open(move || open.get())
        .content(move || box_of(&config.get(), open, query, selected, entries))
        .into_element()
}

/// The window's height from the settings: the padding top and bottom,
/// `max_rows` rows of results, the gap, and the line being typed at —
/// with a little slack, since the field's own height is the platform's.
fn box_height(config: &Config) -> f32 {
    let row = config.font_size * config.line_height + 8.0;
    12.0 + 12.0 + 2.0 + config.max_rows as f32 * row + 24.0 + 8.0
}

/// The window's layer-shell attributes: a panel in `corner`, `gap` from
/// the edges, over docks, and — the launcher's whole point — the
/// keyboard alone while it is open.
fn attributes(config: &Config, open: bool) -> WindowAttributes {
    let mut attributes = WindowAttributes::default();
    attributes.screen_anchor = Some(Some(anchor(config.corner)));
    attributes.screen_margin = Some(Some(size(
        px(config.gap),
        px(config.gap + config.clearance),
    )));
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
    let corner_low = config.corner.is_bottom();
    let window = config.max_rows;
    let rows = {
        let config = config.clone();
        let list = dynamic(move || {
            let shown = entries.get();
            // The keys hold a row of the window that shows — never one
            // scrolled out of the `max_rows` window.
            let held = shown.len().min(config.max_rows);
            let holding = selected.get().min(held.saturating_sub(1));
            shown
                .iter()
                .take(config.max_rows)
                .enumerate()
                .map(|(at, entry)| row(&config, entry, at == holding))
                .collect::<Vec<_>>()
        });
        view().flex_col().child(list).into_element()
    };

    let submit = config.clone();
    let field = input()
        .value(query)
        .on_change(move |word: &str| {
            query.set(word.to_owned());
            // The keys' first hold sits on the row nearest the line
            // being typed at — the list's last from a low corner.
            selected.set(if corner_low {
                entries.get_untracked().len().min(window).saturating_sub(1)
            } else {
                0
            });
        })
        .on_submit(move |_: &str| accept(&submit, open, selected, entries))
        // The field takes the keyboard once the box shows; without it
        // the keys reach the app and land nowhere (a global `on_key`
        // still hears them — Escape works — but nothing to type in).
        .auto_focus(true)
        .font_family(config.font.clone())
        .text_size(px(config.font_size))
        // The entry draws its own words, and a GTK entry knows no text
        // shadow — so its words go unseen and a shadowed copy of them,
        // drawn with the launcher's own texts, speaks in their place.
        // The caret keeps the text's color.
        .text_color(flat(Color::TRANSPARENT))
        .caret_color(Hsla::from(config.text.color))
        // A height of its own line: left unbounded in this unconstrained
        // column the field measures enormous, and the text rides its top
        // — out of the window, never painted.
        .h(px(config.font_size * config.line_height))
        // Its own words end where the setting's caret stands: past the
        // seen ones, so the caret (which follows them) does too.
        .text_right()
        .caret(config.caret.is_some());
    // The field lies over the seen words and reaches one caret's reach
    // past them — into the box's padding, where a caret may stand.
    let field = field
        .absolute()
        .top(px(0.0))
        .bottom(px(0.0))
        .left(px(0.0))
        .right(px(-config.caret.unwrap_or(0.0)))
        .into_element();

    // The seen words of the field: the query, with the shadow, in the
    // row's flow — the row packs it against the corner's edge, the
    // prompt rides just before it, and the words grow inward as typed.
    let ghost = {
        let config = config.clone();
        let right = config.corner.is_right();
        dynamic(move || {
            let words = text(query.get().to_owned())
                .font_family(config.font.clone())
                .text_size(px(config.font_size))
                .line_height(LineHeight::Multiple(config.line_height))
                .number_of_lines(1)
                .min_w(px(0.0))
                .truncate()
                .text_color(flat(config.text.color))
                .text_shadow([shadow_of(&config)]);
            let words = if right { words.text_right() } else { words };
            words.into_element()
        })
    };

    let prompt = line(&config.prompt, config.muted.color, &config);
    let input_line = view()
        .flex_row()
        // Full width, so a right-hand corner's `justify_end` has room to
        // pack the prompt and the words against that edge.
        .w_full()
        .items_center()
        .gap(px(8.0))
        .child(prompt)
        // The holder hugs the seen words; the field lies over it, so
        // both share one box and the caret lands at their end, however
        // wide the prompt before them is.
        .child(view().flex_row().items_center().child(ghost).child(field));
    let input_line = if config.corner.is_right() {
        input_line.justify_end().pr(px(ROW_PAD))
    } else {
        input_line.pl(px(ROW_PAD))
    };
    // The box itself is nothing — no fill, no edge — only the words,
    // carried by their shadow over whatever is on the screen. It fills
    // the window's fixed height and spreads: the rows at the top, the
    // line being typed at at the bottom, wherever the list ends.
    // A low corner packs the whole stack — list, then the line being
    // typed at — against the window's bottom edge; a high one leaves it
    // at the top. The list grows toward the typed line either way.
    let anchored_low = config.corner.is_bottom();
    let box_view = view()
        .w(px(config.width))
        .h_full()
        .flex_col()
        .p(px(12.0))
        .select_none()
        .child(rows)
        .child(input_line.into_element());
    let box_view = if anchored_low {
        box_view.justify_end()
    } else {
        box_view
    };
    box_view.into_element()
}

/// One row of matches: the application's name, plain text with the
/// shadow the settings give it. The row the keys hold speaks in the
/// accent. A right-hand corner hugs its words to that edge.
fn row(config: &Config, entry: &Entry, holding: bool) -> AnyElement {
    let color = if holding {
        config.accent.color
    } else {
        config.text.color
    };
    let row = view()
        .flex_row()
        .px(px(ROW_PAD))
        .py(px(4.0))
        .child(line(&entry.name, color, config));
    if config.corner.is_right() {
        row.justify_end()
    } else {
        row
    }
    .into_element()
}

/// One line of the launcher's text: the settings' face, size, line and
/// shadow. A right-hand corner hugs its words to that edge.
fn line(content: &str, color: Color, config: &Config) -> AnyElement {
    let line = text(content.to_owned())
        .font_family(config.font.clone())
        .text_size(px(config.font_size))
        .line_height(LineHeight::Multiple(config.line_height))
        .number_of_lines(1)
        .min_w(px(0.0))
        .truncate()
        .text_color(flat(color))
        .text_shadow([shadow_of(config)]);
    if config.corner.is_right() {
        line.text_right()
    } else {
        line
    }
    .into_element()
}

/// The text's shadow from the settings: dark ink under the words, so
/// they stay readable over any wallpaper.
fn shadow_of(config: &Config) -> TextShadow {
    let shadow = config.shadow;
    let mut ink = Hsla::from(config.shadow_color.color);
    ink.a *= shadow.opacity;
    TextShadow {
        color: Color::from(ink),
        offset_x: px(shadow.offset),
        offset_y: px(shadow.offset),
        radius: px(shadow.blur),
    }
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

/// Runs the row the keys hold and puts the launcher away.
fn accept(config: &Config, open: Signal<bool>, selected: Signal<usize>, entries: Memo<Vec<Entry>>) {
    let shown = entries.get_untracked();
    // The keys hold a row of the window that shows, not the whole list.
    let held = shown.len().min(config.max_rows);
    if held == 0 {
        return;
    }
    let entry = &shown[selected.get_untracked().min(held - 1)];
    if let Err(e) = crate::apps::run(entry, &config.terminal) {
        log::error!("running {}: {e}", entry.name);
        return;
    }
    open.set(false);
}
