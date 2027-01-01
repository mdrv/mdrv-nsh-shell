//! The control card: the screen's brightness, every sink's volume and
//! the machine's power, in one panel beside the strip.

use std::time::Duration;

use nsh_audio::Audio;
use nsh_base::tooltip;
use nsh_core::{
    desktop::WindowKind,
    element::{AnyElement, SharedString, desktop::window as window_el, dynamic},
    prelude::*,
};

use super::Side;
use crate::ui::{bar_button, slider, text as ui_text, theme, theme::Palette};

/// The card's width, roomy enough for a sink's words and its slider.
const WIDTH: f32 = 340.0;
const PAD: f32 = theme::INSET;

/// The glyphs, in the Nerd Font.
const GEAR: &str = "\u{f013}";
const VOLUME: &str = "\u{f028}";
const MUTED: &str = "\u{f029}";
const SUN: &str = "\u{2600}";
const SLEEP: &str = "\u{f186}";
const REBOOT: &str = "\u{f021}";
const POWER: &str = "\u{f011}";

/// The strip's control button: a press opens the card over this screen,
/// another closes it.
pub(crate) fn toggle(
    shown: Signal<Option<usize>>,
    vertical: bool,
    on_screen: usize,
    palette: &Palette,
) -> AnyElement {
    let open = shown;
    let colors = *palette;
    bar_button()
        .colors(colors)
        .vertical(vertical)
        .selected(move || open.get() == Some(on_screen))
        .accessibility_label("Controls")
        .tooltip(tooltip().child(ui_text::tip("Controls", colors)))
        .on_press(move || {
            if open.get() == Some(on_screen) {
                open.set(None);
            } else {
                open.set(Some(on_screen));
            }
        })
        .child(ui_text::icon(GEAR, colors.text))
        .into_element()
}

/// The control's layer window: the shape the tray's menu proved, opened
/// only while shown.
pub(crate) fn window(
    shown: Signal<Option<usize>>,
    audio: Option<Audio>,
    display: &nsh_core::desktop::Display,
    index: usize,
    side: Signal<Side>,
    confirm: Signal<bool>,
    palette: &Palette,
) -> AnyElement {
    let opened = shown;
    let colors = *palette;
    let width = display.bounds.size.width.0;
    let height = display.bounds.size.height.0;
    window_el()
        .id(format!("control-{index}"))
        .kind(WindowKind::Panel)
        .display(display.id)
        .default_size(size(px(width), px(height)))
        .attributes(crate::modules::menu_layer())
        .open(move || opened.get() == Some(index))
        .content(move || panel(shown, audio.clone(), side.get(), index, confirm, colors))
        .into_element()
}

/// What the window shows: a scrim that closes it, and the card of
/// brightness, sinks and power beside the strip's edge.
fn panel(
    shown: Signal<Option<usize>>,
    audio: Option<Audio>,
    side: Side,
    index: usize,
    confirm: Signal<bool>,
    colors: Palette,
) -> impl IntoElement {
    // The power word waiting for its confirmation, shared by the row's
    // buttons and the confirm card over them.
    let armed = signal(None::<&'static str>);
    let close = shown;
    // The screen's brightness, asked of the backlight while the card is
    // open. The ask rides a task of its own: the effect re-runs only on
    // the card's open, and the task steps off once the card is closed.
    let level: Signal<Option<f32>> = signal(None);
    let value = signal(0.0);
    let follow = value;
    effect(move || {
        let level = level.clone();
        let follow = follow.clone();
        let ends = close.read_only();
        spawn(async move {
            loop {
                let read = brightness::level();
                level.set(read);
                if let Some(read) = read {
                    follow.set(read);
                }
                timer(Duration::from_secs(1)).await;
                if ends.get_untracked() != Some(index) {
                    break;
                }
            }
        });
    });
    let change = move |at: f32| brightness::set(at);
    let mut card = view()
        .absolute()
        .w(px(WIDTH))
        .flex_col()
        .p(px(PAD))
        .gap(px(theme::GAP))
        .rounded(px(theme::RADIUS))
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
        .shadow_2xl()
        .child(
            // The brightness: a row of sun and slider and share.
            view()
                .flex_row()
                .items_center()
                .gap(px(theme::GAP))
                .child(ui_text::icon(SUN, colors.muted))
                .child(slider(
                    value,
                    None,
                    Some("Brightness".into()),
                    change,
                    || {},
                    colors,
                ))
                .child(
                    // A fixed box wide enough for "100%": the digits
                    // grow inside it, the rail beside it never moves.
                    view().w(px(34.0)).child(
                        text(move || format!("{}%", (value.get() * 100.0) as u32))
                            .font_family(theme::FONT)
                            .text_size(px(theme::TEXT))
                            .number_of_lines(1)
                            .tabular_nums()
                            .text_color(colors.muted),
                    ),
                ),
        );
    if let Some(audio) = audio {
        card = card
            .child(rule(colors))
            .child(sinks(audio, colors))
            .child(rule(colors));
    }
    card = card.child(power(&armed, confirm, colors));
    card = card.child(confirms(&armed, colors));
    let mut placed = card;
    placed = match side {
        Side::Top => placed.top(px(theme::HEIGHT)).right(px(theme::INSET)),
        Side::Left => placed.left(px(theme::HEIGHT)).bottom(px(theme::INSET)),
        Side::Right => placed.right(px(theme::HEIGHT)).bottom(px(theme::INSET)),
        Side::Bottom => placed.bottom(px(theme::HEIGHT)).right(px(theme::INSET)),
    };
    // Nothing mounts while the card is away: a closed window's views
    // keep their place in the pick tree, and the full-screen scrim left
    // mounted would take the screen's presses forever.
    dynamic(move || {
        if shown.get() != Some(index) {
            return None;
        }
        let card = placed.clone();
        let close = close.clone();
        Some(
            view()
                .w_full()
                .h_full()
                // The wash keeps the window's first frame painting
                // something: a first frame with nothing to paint never
                // commits, and the window never maps.
                .child(
                    view()
                        .w_full()
                        .h_full()
                        .bg(colors.painted(0.02))
                        .on_press(move || close.set(None)),
                )
                .child(card)
                .into_element(),
        )
    })
}

/// A hairline between the card's sections.
fn rule(colors: Palette) -> AnyElement {
    view()
        .w_full()
        .h(px(theme::SEPARATOR))
        .bg(colors.separator)
        .into_element()
}

/// The machine's sinks: a row per way out, its words a press away from
/// being the default, its volume a slider, its mute a button.
fn sinks(audio: Audio, colors: Palette) -> AnyElement {
    dynamic(move || {
        let audio = audio.clone();
        let list = audio.sinks().get();
        let rows = view().flex_col().gap(px(theme::GAP));
        let mut rows = rows;
        for sink in &list.list {
            rows = rows.children(sink_row(&audio, sink.clone(), colors));
        }
        rows.into_element()
    })
}

/// One sink's row: the words (a press makes it the default), then its
/// slider and its mute.
fn sink_row(audio: &Audio, sink: nsh_audio::Sink, colors: Palette) -> Vec<AnyElement> {
    let audio = audio.clone();
    // The volume a hand moves, following what the daemon says when it
    // is not being moved.
    let value = signal(sink.volume);
    let truth_audio = audio.clone();
    let truth_name = sink.name.clone();
    let truth = computed(move || {
        truth_audio
            .sinks()
            .get()
            .list
            .iter()
            .find(|s| s.name == truth_name)
            .map(|s| s.volume)
            .unwrap_or(0.0)
    });
    let change_audio = audio.clone();
    let change_name = sink.name.clone();
    let change = move |at: f32| change_audio.set_volume(&change_name, at);
    let glyph = if sink.mute { MUTED } else { VOLUME };
    let words: SharedString = sink.description.clone().into();
    let port: Option<SharedString> = sink.port.clone().map(Into::into);
    let words_audio = audio.clone();
    let words_name = sink.name.clone();
    let tone = if sink.default {
        colors.text
    } else {
        colors.muted
    };
    let mute_audio = audio.clone();
    let mute_name = sink.name.clone();
    let mute = sink.mute;
    vec![
        view()
            .flex_row()
            .items_center()
            .gap(px(theme::GAP))
            .child(ui_text::icon(glyph, colors.muted))
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .on_press(move || words_audio.set_default(&words_name))
                    .child(ui_text::ellipsis(words, tone)),
            )
            .children(port.map(|port| {
                text(port)
                    .font_family(theme::FONT)
                    .text_size(px(theme::TEXT))
                    .number_of_lines(1)
                    .text_color(colors.muted)
            }))
            .into_element(),
        view()
            .flex_row()
            .items_center()
            .gap(px(theme::GAP))
            .child(slider(
                value,
                Some(truth),
                Some("Volume".into()),
                change,
                || {},
                colors,
            ))
            .child(
                // A fixed box wide enough for "100%": the digits grow
                // inside it, the rail beside it never moves.
                view().w(px(34.0)).child(
                    text(move || format!("{}%", (value.get() * 100.0) as u32))
                        .font_family(theme::FONT)
                        .text_size(px(theme::TEXT))
                        .number_of_lines(1)
                        .tabular_nums()
                        .text_color(colors.muted),
                ),
            )
            .child(
                bar_button()
                    .colors(colors)
                    .accessibility_label(if mute { "Unmute" } else { "Mute" })
                    .on_press(move || mute_audio.set_mute(&mute_name, !mute))
                    .child(ui_text::icon(glyph, colors.muted)),
            )
            .into_element(),
    ]
}

/// The machine's power: each button arms its word (the settings ask for
/// it; the confirm card takes the ask from there), or answers at once
/// when the settings say the card stays away.
fn power(
    armed: &Signal<Option<&'static str>>,
    confirm: Signal<bool>,
    colors: Palette,
) -> AnyElement {
    let armed = armed.clone();
    let act = move |word: &'static str| {
        if !confirm.get_untracked() {
            armed.set(None);
            nsh_dbus::logind::act(word);
            return;
        }
        armed.set(Some(word));
        // An ask left waiting is taken back: a card opened by mistake
        // closes itself before it outlives the thought that opened it.
        let disarm = armed;
        spawn(async move {
            timer(Duration::from_secs(10)).await;
            if disarm.get_untracked().is_some() {
                disarm.set(None);
            }
        });
    };
    let row = view().flex_row().items_center().gap(px(theme::GAP));
    row.child(power_button(
        SLEEP,
        "suspend",
        "Suspend",
        &armed,
        colors,
        act.clone(),
    ))
    .child(power_button(
        REBOOT,
        "reboot",
        "Reboot",
        &armed,
        colors,
        act.clone(),
    ))
    .child(power_button(
        POWER,
        "poweroff",
        "Power off",
        &armed,
        colors,
        act,
    ))
    .into_element()
}

/// One of the power row's buttons: lit while its word waits.
fn power_button(
    glyph: &'static str,
    word: &'static str,
    label: &'static str,
    armed: &Signal<Option<&'static str>>,
    colors: Palette,
    act: impl Fn(&'static str) + Clone + 'static,
) -> AnyElement {
    let armed = armed.clone();
    let is_armed = move || armed.get() == Some(word);
    let act = act.clone();
    let arm = move || act(word);
    bar_button()
        .colors(colors)
        .selected(is_armed)
        .accessibility_label(label)
        .tooltip(tooltip().child(ui_text::tip(label, colors)))
        .on_press(arm)
        .child(ui_text::icon(glyph, colors.text))
        .into_element()
}

/// What a word asks, as the confirm card says it: the question above and
/// the button that answers it.
fn words(word: &'static str) -> (&'static str, &'static str) {
    match word {
        "suspend" => ("Suspend the machine?", "Suspend"),
        "reboot" => ("Reboot the machine?", "Reboot"),
        _ => ("Power off the machine?", "Power off"),
    }
}

/// The confirm card a waiting ask lays over the card's rows: the
/// question, and the two answers — take it back, or go through with it.
fn confirms(armed: &Signal<Option<&'static str>>, colors: Palette) -> AnyElement {
    let armed = armed.clone();
    let take_back = move || armed.set(None);
    let armed_go = armed.clone();
    let go = move || {
        if let Some(word) = armed_go.get_untracked() {
            armed_go.set(None);
            nsh_dbus::logind::act(word);
        }
    };
    let armed_title = armed.clone();
    let armed_go_label = armed.clone();
    view()
        .absolute()
        .top(px(0.0))
        .right(px(0.0))
        .bottom(px(0.0))
        .left(px(0.0))
        .rounded(px(theme::RADIUS))
        .bg(colors.surface)
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(PAD))
        .style_with(move |s| if armed.get().is_none() { s.hidden() } else { s })
        .child(
            text(move || SharedString::from(words(armed_title.get().unwrap_or("")).0))
                .font_family(theme::FONT)
                .text_size(px(theme::TEXT))
                .number_of_lines(1)
                .text_color(colors.text),
        )
        .child(
            view()
                .h(px(theme::TARGET))
                .flex_row()
                .items_center()
                .gap(px(theme::GAP))
                .child(
                    bar_button()
                        .colors(colors)
                        .accessibility_label("Cancel")
                        .on_press(take_back)
                        .child(ui_text::label("Cancel", colors.text)),
                )
                .child(
                    bar_button()
                        .selected(true)
                        .accessibility_label(move || {
                            SharedString::from(
                                words(armed_go_label.get_untracked().unwrap_or("")).1,
                            )
                        })
                        .on_press(go)
                        .child(ui_text::label(
                            move || {
                                SharedString::from(
                                    words(armed_go_label.get_untracked().unwrap_or("")).1,
                                )
                            },
                            colors.text,
                        )),
                ),
        )
        .into_element()
}

/// The screen's brightness, as a fraction of the backlight's range.
mod brightness {
    use std::process::Command;

    /// What the backlight is at now, from `brightnessctl`'s machine
    /// row.
    pub fn level() -> Option<f32> {
        let row = Command::new("brightnessctl").arg("-m").output().ok()?;
        let row = String::from_utf8_lossy(&row.stdout);
        let row = row.lines().next()?;
        // The machine row reads `name,class,cur,share%,max` on this
        // machine: what is at is the number before the share, the full
        // range the one after it.
        let fields = row.split(',').collect::<Vec<_>>();
        let share = fields.iter().position(|field| field.ends_with('%'))?;
        let at: f32 = fields[..share].iter().rev().find_map(|f| f.parse().ok())?;
        let full: f32 = fields[share + 1..].iter().find_map(|f| f.parse().ok())?;
        (full > 0.0).then(|| (at / full).clamp(0.0, 1.0))
    }

    /// Asks `brightnessctl` for a share, on a thread of its own: a
    /// card's slider never waits for the answer.
    pub fn set(fraction: f32) {
        let share = (fraction.clamp(0.0, 1.0) * 100.0).round() as u32;
        std::thread::Builder::new()
            .name("nsh-brightness".to_owned())
            .spawn(move || {
                if let Err(error) = Command::new("brightnessctl")
                    .arg("set")
                    .arg(format!("{share}%"))
                    .output()
                {
                    log::warn!("the brightness did not go to {share}%: {error}");
                }
            })
            .map(|_| ())
            .unwrap_or_else(|_| log::warn!("the brightness could not be asked"));
    }
}
