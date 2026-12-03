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
use crate::ui::text as ui_text;
use crate::ui::{bar_button, slider, theme};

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
pub(crate) fn toggle(shown: Signal<Option<usize>>, vertical: bool, on_screen: usize) -> AnyElement {
    let open = shown;
    bar_button()
        .vertical(vertical)
        .selected(move || open.get() == Some(on_screen))
        .accessibility_label("Controls")
        .tooltip(tooltip().child(ui_text::tip("Controls")))
        .on_press(move || {
            if open.get() == Some(on_screen) {
                open.set(None);
            } else {
                open.set(Some(on_screen));
            }
        })
        .child(ui_text::icon(GEAR, theme::colors::TEXT))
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
) -> AnyElement {
    let opened = shown;
    let width = display.bounds.size.width.0;
    let height = display.bounds.size.height.0;
    window_el()
        .id(format!("control-{index}"))
        .kind(WindowKind::Panel)
        .display(display.id)
        .default_size(size(px(width), px(height)))
        .attributes(crate::modules::menu_layer())
        .open(move || opened.get() == Some(index))
        .content(move || panel(shown, audio.clone(), side.get(), index))
        .into_element()
}

/// What the window shows: a scrim that closes it, and the card of
/// brightness, sinks and power beside the strip's edge.
fn panel(
    shown: Signal<Option<usize>>,
    audio: Option<Audio>,
    side: Side,
    index: usize,
) -> impl IntoElement {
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
        .bg(theme::colors::SURFACE)
        .border_1()
        .border_color(theme::colors::BORDER)
        .shadow_2xl()
        .child(
            // The brightness: a row of sun and slider and share.
            view()
                .flex_row()
                .items_center()
                .gap(px(theme::GAP))
                .child(ui_text::icon(SUN, theme::colors::MUTED))
                .child(slider(
                    value,
                    None,
                    Some("Brightness".into()),
                    change,
                    || {},
                ))
                .child(
                    text(move || format!("{}%", (value.get() * 100.0) as u32))
                        .font_family(theme::FONT)
                        .text_size(px(theme::TEXT))
                        .number_of_lines(1)
                        .tabular_nums()
                        .text_color(theme::colors::MUTED),
                ),
        );
    if let Some(audio) = audio {
        card = card.child(rule()).child(sinks(audio)).child(rule());
    }
    card = card.child(power());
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
                        .bg(theme::bar(0.02))
                        .on_press(move || close.set(None)),
                )
                .child(card)
                .into_element(),
        )
    })
}

/// A hairline between the card's sections.
fn rule() -> AnyElement {
    view()
        .w_full()
        .h(px(theme::SEPARATOR))
        .bg(theme::colors::SEPARATOR)
        .into_element()
}

/// The machine's sinks: a row per way out, its words a press away from
/// being the default, its volume a slider, its mute a button.
fn sinks(audio: Audio) -> AnyElement {
    dynamic(move || {
        let audio = audio.clone();
        let list = audio.sinks().get();
        let rows = view().flex_col().gap(px(theme::GAP));
        let mut rows = rows;
        for sink in &list.list {
            rows = rows.children(sink_row(&audio, sink.clone()));
        }
        rows.into_element()
    })
}

/// One sink's row: the words (a press makes it the default), then its
/// slider and its mute.
fn sink_row(audio: &Audio, sink: nsh_audio::Sink) -> Vec<AnyElement> {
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
        theme::colors::TEXT
    } else {
        theme::colors::MUTED
    };
    let mute_audio = audio.clone();
    let mute_name = sink.name.clone();
    let mute = sink.mute;
    vec![
        view()
            .flex_row()
            .items_center()
            .gap(px(theme::GAP))
            .child(ui_text::icon(glyph, theme::colors::MUTED))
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
                    .text_color(theme::colors::MUTED)
            }))
            .into_element(),
        view()
            .flex_row()
            .items_center()
            .gap(px(theme::GAP))
            .child(slider(value, Some(truth), None, change, || {}))
            .child(
                bar_button()
                    .accessibility_label(if mute { "Unmute" } else { "Mute" })
                    .on_press(move || mute_audio.set_mute(&mute_name, !mute))
                    .child(ui_text::icon(glyph, theme::colors::MUTED)),
            )
            .into_element(),
    ]
}

/// The machine's power: sleep without asking, the others with a second
/// press to be sure (the first turns the button red).
fn power() -> AnyElement {
    let armed = signal(None::<&'static str>);
    let act = move |word: &'static str| {
        if word == "suspend" {
            armed.set(None);
            nsh_dbus::logind::act(word);
            return;
        }
        if armed.get() == Some(word) {
            armed.set(None);
            nsh_dbus::logind::act(word);
        } else {
            armed.set(Some(word));
            let disarm = armed;
            spawn(async move {
                timer(Duration::from_secs(3)).await;
                if disarm.get_untracked() == Some(word) {
                    disarm.set(None);
                }
            });
        }
    };
    let row = view().flex_row().items_center().gap(px(theme::GAP));
    row.child(power_button(SLEEP, "Suspend", &armed, act.clone()))
        .child(power_button(REBOOT, "Reboot", &armed, act.clone()))
        .child(power_button(POWER, "Power off", &armed, act))
        .into_element()
}

/// One of the power row's buttons: red while its word is armed.
fn power_button(
    glyph: &'static str,
    label: &'static str,
    armed: &Signal<Option<&'static str>>,
    act: impl Fn(&'static str) + Clone + 'static,
) -> AnyElement {
    let armed = armed.clone();
    let is_armed = move || armed.get() == Some(glyph);
    let act = act.clone();
    let arm = move || act(glyph);
    bar_button()
        .selected(is_armed)
        .accessibility_label(label)
        .tooltip(tooltip().child(ui_text::tip(label)))
        .on_press(arm)
        .child(ui_text::icon(glyph, theme::colors::TEXT))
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
