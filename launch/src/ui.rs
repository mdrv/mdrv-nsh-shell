//! The launcher's window and the box inside it. One layer-shell window,
//! tucked in a corner of the screen's first display: while it is open its
//! keyboard is `exclusive` — every key is the launcher's — and closed it
//! takes none at all. The row the keys hold may show itself in a second
//! window of its own across the corner — a picture, an icon — that never
//! takes the keyboard.

use std::sync::Arc;

use nsh_core::{
    Color, Hsla, LineHeight, ResizeMode, TextShadow,
    desktop::{
        Display, WindowAnchor, WindowAttributes, WindowExclusiveZone, WindowKind,
        WindowLayerKeyboard,
    },
    element::{AdaptiveColor, AnyElement, ImageSrc, desktop::window as window_el, image, input},
    prelude::*,
};
use nsh_tray::model::theme_icon;

use crate::{
    config::{Config, Corner},
    shell::State,
    source::{Preview, Row},
};

/// The room a row of words keeps from the box's edge — the list's rows
/// and the line being typed at end at the same line, so the box reads
/// as one column of words.
const ROW_PAD: f32 = 8.0;
/// The little icon an application's row carries at its left.
const ROW_ICON: f32 = 20.0;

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
pub(crate) fn window(display: &Display, state: State, rows: Memo<Vec<Row>>) -> AnyElement {
    let id = format!("launch-{:?}", display.id);
    let config_now = state.config.get_untracked();
    window_el()
        .id(id)
        .kind(WindowKind::Panel)
        .display(display.id)
        // A fixed height: the compositor never resizes the surface when
        // the list grows or shrinks, so nothing on the screen shifts —
        // the rows grow downward toward a field that holds its place.
        .default_size(size(px(config_now.width), px(box_height(&config_now))))
        .attributes(move || attributes(&state.config.get(), state.open.get()))
        .open(move || state.open.get())
        .content(move || box_of(&state.config.get(), state, rows))
        .into_element()
}

/// The preview's window on `display`: right above the box (below it on
/// a top corner), the box's size. It never takes the keyboard, and it
/// is only there while the box is open and the row the keys hold has
/// something to show.
pub(crate) fn preview_window(display: &Display, state: State) -> AnyElement {
    let id = format!("launch-preview-{:?}", display.id);
    let config_now = state.config.get_untracked();
    window_el()
        .id(id)
        .kind(WindowKind::Panel)
        .display(display.id)
        .default_size(size(px(config_now.width), px(box_height(&config_now))))
        .attributes(move || preview_attributes(&state.config.get()))
        .open(move || state.open.get() && state.config.get().preview && state.held.get().is_some())
        // A dynamic: the window's content is mounted once, so the
        // held row's picture is asked for through one, like the prompt.
        .content(move || dynamic(move || preview_of(&state.config.get(), state.held.get())))
        .into_element()
}

/// The preview's layer-shell attributes: the box's own corner and side
/// margins, but stacked one box's height farther from the screen's
/// edge — above the box on a bottom corner, below it on a top one —
/// over docks, and never the keyboard.
fn preview_attributes(config: &Config) -> WindowAttributes {
    let mut attributes = WindowAttributes::default();
    attributes.screen_anchor = Some(Some(anchor(config.corner)));
    let apart = config.gap + config.clearance + box_height(config) + config.gap;
    attributes.screen_margin = Some(Some(size(px(config.gap), px(apart))));
    attributes.exclusive_zone = Some(WindowExclusiveZone::Ignore);
    attributes.layer_keyboard = Some(WindowLayerKeyboard::None);
    attributes.transparent = Some(true);
    attributes
}

/// What the preview shows while the keys hold a row: its picture fitted
/// to the box's height, hugging the edge that faces the box, or its
/// theme icon at the row's size, centered. Nothing when the row has
/// none — the window stays closed then ([`preview_window`]).
fn preview_of(config: &Config, preview: Option<Preview>) -> AnyElement {
    let Some(preview) = preview else {
        return view().into_element();
    };
    match preview {
        Preview::Image(path) => {
            let image = image(path)
                .object_fit(ResizeMode::Contain)
                .w_full()
                .h_full();
            let image = if config.corner.is_right() {
                image.object_right()
            } else {
                image.object_left()
            };
            image.into_element()
        }
        Preview::Icon(name) => {
            // The image element rasters bitmaps, so an svg theme icon
            // counts as none and the preview shows nothing.
            let path = theme_icon(name.trim(), None, 96)
                .filter(|path| path.extension().is_none_or(|extension| extension != "svg"));
            let Some(path) = path else {
                return view().into_element();
            };
            // The icon packs against the corner the box faces — right
            // beside it, not adrift in the middle of the window.
            let held = view().w_full().h_full().flex_row().child(
                image(ImageSrc::from(path.to_string_lossy().into_owned()))
                    .w(px(96.0))
                    .h(px(96.0)),
            );
            let held = if config.corner.is_bottom() {
                held.items_end()
            } else {
                held.items_start()
            };
            let held = if config.corner.is_right() {
                held.justify_end()
            } else {
                held.justify_start()
            };
            held.into_element()
        }
    }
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
fn box_of(config: &Config, state: State, rows: Memo<Vec<Row>>) -> AnyElement {
    let config = Arc::new(config.clone());
    let corner_low = config.corner.is_bottom();
    let selected = state.selected;
    let list = {
        let config = config.clone();
        let list = dynamic(move || {
            let shown = rows.get();
            // The keys hold the whole list — the best match is the
            // first — and the box shows `max_rows` of them, rolling its
            // window along: on a low corner the held rank climbs from
            // the typed line and the window follows it up, on a high
            // one it walks down from it. Either way the rank the keys
            // hold stays in the window.
            let holding = selected.get().min(shown.len().saturating_sub(1));
            let first = if corner_low {
                holding.saturating_sub(config.max_rows.saturating_sub(1))
            } else {
                holding
            };
            let last = (first + config.max_rows).min(shown.len());
            // Bottom-up: the window's first rank paints nearest the
            // typed line, its last one farthest from it.
            let ranks: Vec<usize> = if corner_low {
                (first..last).rev().collect()
            } else {
                (first..last).collect()
            };
            ranks
                .iter()
                .map(|rank| row(&config, &shown[*rank], *rank == holding))
                .collect::<Vec<_>>()
        });
        // The list is the box's width, not its widest row's: a long row
        // (see `row`) then shrinks its label instead.
        view()
            .flex_col()
            .w_full()
            .min_w(px(0.0))
            .child(list)
            .into_element()
    };

    let field = input()
        .element_ref(&state.field)
        .value(state.query)
        .on_change(move |word: &str| {
            state.query.set(word.to_owned());
            // Every change of what is typed starts the keys on the best
            // match — the list's first rank, nearest the typed line
            // wherever the corner paints it.
            state.selected.set(0);
        })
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
            let words = text(state.query.get().to_owned())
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

    // The active source's prompt: `run:` for the applications, a menu's
    // own for it.
    let prompt = {
        let config = config.clone();
        // A dynamic: the window's content is mounted once, so the prompt
        // follows the active source only if it reads it for itself.
        dynamic(move || {
            let prompt = state
                .sources
                .get()
                .get(&state.active.get())
                .map(|source| source.prompt(&config))
                .unwrap_or_default();
            line(&prompt, config.muted.color, &config)
        })
    };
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
        .child(list)
        .child(input_line.into_element());
    let box_view = if anchored_low {
        box_view.justify_end()
    } else {
        box_view
    };
    box_view.into_element()
}

/// One row of the list: its label, plain text with the shadow the
/// settings give it, and the words the source knows besides it — a
/// window's workspace and class — in the muted color, before the label.
/// The rank the keys hold speaks in the accent. A right-hand corner
/// hugs its words to that edge.
fn row(config: &Config, row: &Row, holding: bool) -> AnyElement {
    let color = if holding {
        config.accent.color
    } else {
        config.text.color
    };
    // The label takes the room its detail leaves. A bare text never
    // shrinks — its least width is its content's, whatever `min_w` says —
    // so a view stands between: it is the one that shrinks, and the width
    // it ends at (`max_w` on the words) is the box the truncation cuts at.
    let label = view()
        .min_w(px(0.0))
        .flex_shrink(1.0)
        .child(line(&row.label, color, config))
        .into_element();
    let detail = row
        .detail
        .as_ref()
        .map(|detail| kept(detail, config.muted.color, config));
    // An application's row carries its theme icon at the left, a small
    // one — the row is a word, the picture a hint. A wallpaper's picture
    // stays in the preview window: only icon previews draw here.
    let glyph = match &row.preview {
        Some(Preview::Icon(name)) => theme_icon(name.trim(), None, 32)
            .filter(|path| path.extension().is_none_or(|ext| ext != "svg"))
            .map(|path| {
                image(
                    ImageSrc::from(path.to_string_lossy().into_owned())
                        .size(size(px(ROW_ICON), px(ROW_ICON))),
                )
                .w(px(ROW_ICON))
                .h(px(ROW_ICON))
                .flex_shrink(0.0)
                .into_element()
            }),
        _ => None,
    };
    // A row is the list's width, whatever it holds: a long label shrinks
    // to the room its detail leaves, down to an ellipsis.
    let view = view()
        .flex_row()
        .items_center()
        .w_full()
        .min_w(px(0.0))
        .gap(px(8.0))
        .px(px(ROW_PAD))
        .py(px(4.0));
    let view = match glyph {
        Some(glyph) => view.child(glyph),
        None => view,
    };
    let view = match detail {
        Some(detail) => view.child(detail),
        None => view,
    };
    let view = view.child(label);
    if config.corner.is_right() {
        view.justify_end()
    } else {
        view
    }
    .into_element()
}

/// One line of the launcher's text: the settings' face, size, line and
/// shadow. A right-hand corner hugs its words to that edge.
fn line(content: &str, color: Color, config: &Config) -> AnyElement {
    words(content, color, config, false)
}

/// As [`line`], kept whole when the row it shares runs out of room: a
/// long label gives way first.
fn kept(content: &str, color: Color, config: &Config) -> AnyElement {
    words(content, color, config, true)
}

fn words(content: &str, color: Color, config: &Config, kept: bool) -> AnyElement {
    let line = text(content.to_owned())
        .font_family(config.font.clone())
        .text_size(px(config.font_size))
        .line_height(LineHeight::Multiple(config.line_height))
        .number_of_lines(1)
        .min_w(px(0.0))
        .truncate()
        .text_color(flat(color))
        .text_shadow([shadow_of(config)]);
    let line = if config.corner.is_right() {
        line.text_right()
    } else {
        line
    };
    let line = if kept {
        line.flex_shrink_0()
    } else {
        line.max_w(relative(1.0))
    };
    line.into_element()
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
