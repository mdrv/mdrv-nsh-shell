//! The bar's windows: a strip along one edge of every screen (the bottom
//! one unless the settings name another, see [`crate::config`]), the sliver
//! that brings a hidden strip back on that edge, and the on-screen keyboard
//! ([`osk`]) above the strip. The strip keeps no room for itself and does
//! not move for the keyboard's room either (`exclusiveZone: ignore`, the
//! fork's `-1`): it stays on the edge, the windows the keyboard pushes go
//! under it, and the compositor's gaps keep them clear of it. The keyboard
//! does keep room, so the windows move up for it.
//!
//! `mdrv-bar toggle` hides and shows the strip from a compositor key
//! binding (the command socket), `super+b` does the same where the
//! desktop's global shortcuts take it ([`TOGGLE`]), and the strip's last
//! button hides it. `mdrv-bar osk` and the strip's keyboard button show
//! the keyboard and hide it. `mdrv-bar top` / `bottom` / `left` / `right`
//! move the strip to an edge at once, `mdrv-bar flip` to the edge across
//! from the one it lies on, and `mdrv-bar reload` reads the settings file
//! again — as its watcher does when the file changes.

use std::sync::Arc;

use nsh_audio::Audio;
use nsh_core::{
    desktop::{
        Display, WindowAnchor, WindowAttributes, WindowExclusiveZone, WindowKind,
        WindowLayerKeyboard,
    },
    element::{
        ElementRef, SharedString, desktop as desktop_el, desktop::window as window_el, effect,
        element_ref,
    },
    prelude::*,
};
use nsh_hyprland::Hyprland;
use nsh_mpris::Mpris;
use nsh_osk::Osk;
use nsh_upower::Upower;

use crate::{
    config::{self, Part},
    ipc::{self, Command, Item},
    modules, osk,
    ui::{self, theme, theme::Palette},
};

/// The services the strip reads, those the machine answers with; a strip
/// shows what it has and nothing for the rest.
#[derive(Clone)]
struct Services {
    /// The compositor, when its sockets were found.
    hypr: Option<Hyprland>,
    /// The session bus's players, when it answers.
    mpris: Option<Mpris>,
    /// The system bus's power daemon, when it answers.
    upower: Option<Upower>,
    /// The on-screen keyboard, when its keymap compiled: it reaches the
    /// compositor's virtual keyboard from a thread, and comes back on its
    /// own while it cannot.
    osk: Option<Osk>,
    /// The machine's sinks, when `pactl` answered.
    audio: Option<Audio>,
}

impl std::fmt::Debug for Services {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Services")
            .field("hypr", &self.hypr.is_some())
            .field("mpris", &self.mpris.is_some())
            .field("upower", &self.upower.is_some())
            .field("osk", &self.osk.is_some())
            .field("audio", &self.audio.is_some())
            .finish()
    }
}

/// The edge of the screen the strip lies on: the bottom edge unless the
/// settings say otherwise, moved by `mdrv-bar top` and its kin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Side {
    /// The top edge: the strip under the screen's top, the sliver at it.
    Top,
    /// The bottom edge: the strip over the screen's bottom, the sliver at
    /// it, and the keyboard above the strip.
    Bottom,
    /// The left edge, end to end.
    Left,
    /// The right edge, end to end.
    Right,
}

impl Side {
    /// Every edge, as the settings' `position` and the commands name them.
    const ALL: [Self; 4] = [Self::Top, Self::Bottom, Self::Left, Self::Right];

    /// The edge `word` names, when it names one.
    pub(crate) fn parse(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|side| side.name() == word.trim())
    }

    /// The edge's name, as the settings and the commands spell it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    /// Whether the strip stands along a vertical edge, a column of its
    /// controls: they have the strip's height for their width there.
    pub(crate) fn vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    /// The edge, end to end, as a layer window's anchor.
    pub(crate) fn anchor(self) -> WindowAnchor {
        match self {
            Self::Top => WindowAnchor::FullTop,
            Self::Bottom => WindowAnchor::FullBottom,
            Self::Left => WindowAnchor::FullLeft,
            Self::Right => WindowAnchor::FullRight,
        }
    }

    /// The strip's place while it is away: a strip's length out past the
    /// edge it lies on (up and left are the negative ways), no way along
    /// the edge. The strip arrives from there and leaves toward it.
    pub(crate) fn away(self) -> (f32, f32) {
        match self {
            Self::Top => (0.0, -theme::HEIGHT),
            Self::Bottom => (0.0, theme::HEIGHT),
            Self::Left => (-theme::HEIGHT, 0.0),
            Self::Right => (theme::HEIGHT, 0.0),
        }
    }

    /// The edge across from this one, along the same axis: `mdrv-bar
    /// flip` moves the strip there.
    pub(crate) fn flip(self) -> Self {
        match self {
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    /// The command that moves the strip to this edge.
    #[cfg(test)]
    pub(crate) fn command(self) -> Command {
        match self {
            Self::Top => Command::Top,
            Self::Bottom => Command::Bottom,
            Self::Left => Command::Left,
            Self::Right => Command::Right,
        }
    }

    /// The way the strip's hide button points: off the edge, where the
    /// strip goes.
    pub(crate) fn hide_glyph(self) -> &'static str {
        match self {
            Self::Top => "▴",
            Self::Bottom => "▾",
            Self::Left => "◂",
            Self::Right => "▸",
        }
    }
}

/// The keystroke that shows or hides the strip where the desktop's global
/// shortcuts take it.
pub(crate) const TOGGLE: &str = "super+b";

/// The sliver's thickness: a finger's edge at the strip's edge of the
/// screen.
const REVEAL: f32 = 8.0;

/// How still the settings file has to lie before its watcher reads it:
/// an editor writes it in pieces.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(150);

/// Layer attributes for a window along `anchor`: no margin, no room kept
/// for it — and no moving for another window's room either, so a strip
/// stays on its edge while the keyboard above it takes its room — no
/// keyboard, and the content's colored views shaping it.
pub(crate) fn layer(anchor: WindowAnchor) -> WindowAttributes {
    let mut attributes = WindowAttributes::default();
    attributes.screen_anchor = Some(Some(anchor));
    attributes.screen_margin = Some(Some(size(px(0.0), px(0.0))));
    attributes.exclusive_zone = Some(WindowExclusiveZone::Ignore);
    attributes.layer_keyboard = Some(WindowLayerKeyboard::None);
    attributes.transparent = Some(true);
    attributes
}

/// What a window's build needs of a compositor's monitor: its name, and
/// whether it has focus. Nothing else of it — a workspace moving or a
/// window gaining focus changes a `Monitor` but not this, so the strip's
/// windows are not built again (and the strip would not play its arrival
/// again) while the user works.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MonitorBrief {
    /// The compositor's name for the screen, as `eDP-1`.
    name: SharedString,
    /// Whether the user is working on it.
    focused: bool,
}

/// The compositor's monitor behind `display`: the one named in the
/// display's name (the platform describes a screen by its make and
/// connector, as `AU Optronics 0x222D (eDP-1)`; the compositor calls it
/// `eDP-1`), else the one the user looks at for the primary display.
pub(crate) fn monitor_of<'a>(
    name: &str,
    primary: bool,
    monitors: &'a [MonitorBrief],
) -> Option<&'a MonitorBrief> {
    monitors
        .iter()
        .find(|monitor| name.contains(monitor.name.as_str()))
        .or_else(|| {
            primary
                .then(|| monitors.iter().find(|monitor| monitor.focused))
                .flatten()
        })
}

/// The app's root: the strip's windows, and a host window the window
/// model keeps hidden.
#[component]
pub fn Bar() -> impl IntoElement {
    let upower = match Upower::connect() {
        Ok(upower) => Some(upower),
        Err(e) => {
            log::warn!("UPower: {e}; the strip shows no battery");
            None
        }
    };
    let hypr = match Hyprland::connect() {
        Ok(hypr) => Some(hypr),
        Err(e) => {
            log::warn!("Hyprland: {e}; the strip shows no workspaces");
            None
        }
    };
    let mpris = match Mpris::connect() {
        Ok(mpris) => Some(mpris),
        Err(e) => {
            log::warn!("MPRIS: {e}; the strip shows no media");
            None
        }
    };
    let tray = match nsh_tray::Tray::connect() {
        Ok(tray) => Some(tray),
        Err(e) => {
            log::warn!("tray: {e}; the strip shows no tray items");
            None
        }
    };
    let keyboard = match Osk::connect() {
        Ok(keyboard) => Some(keyboard),
        Err(e) => {
            log::warn!("osk: {e}; the strip shows no keyboard");
            None
        }
    };
    let menus = modules::menus();
    let services = Services {
        hypr,
        mpris,
        upower,
        osk: keyboard,
        audio: Audio::connect().ok(),
    };
    let command_tray = tray.clone();
    let command_osk = services.osk.clone();
    // The settings: the file's at first (the defaults when there is no
    // file or it does not read), the file's again on a reload.
    let (config, config_path) = config::load();
    let side = signal(config.side);
    let bar_opacity = signal(config.bar);
    let keyboard_opacity = signal(config.keyboard);
    let locale = signal(config.locale);
    let power_confirm = signal(config.power_confirm);
    // The strip's colors and the things it shows: a reload paints again,
    // and builds the strip again in the list's order.
    let palette = signal(config.colors);
    let parts = signal(config.modules);
    // What the user wants, and whether the strip's window is up: the
    // strip slides out before its window goes.
    let shown = signal(true);
    let mounted = signal(false);
    // Which screen's clock shows what beside itself, or nothing.
    let clock_showing = signal(None);
    let ws_showing: modules::WsShowing = signal(None);
    // The emoji picker, per screen, and the emoji typed through it.
    let emoji_showing = signal(None);
    let emoji_recent = signal(modules::recent_load());
    // The control card, per screen.
    let control_showing = signal(None);
    // A hidden strip has no clock and no workspace numbers to show
    // anything beside: the cards go with it.
    effect({
        let (hidden_by, clock, cards) = (shown, clock_showing, ws_showing);
        move || {
            if !hidden_by.get() {
                clock.set(None);
                cards.set(None);
            }
        }
    });
    let command_emoji = emoji_showing;
    let command_control = control_showing;
    spawn(async move {
        if !desktop_el::register_global_shortcut(TOGGLE, move || shown.set(!shown.get())).await {
            log::warn!(
                "the system did not take the {TOGGLE} shortcut; \
                `mdrv-bar toggle` still reaches the bar"
            );
        }
    });
    effect(move || {
        if shown.get() {
            mounted.set(true);
        }
    });

    // The queue the socket's words and the file's reloads arrive on. The
    // socket is the only way into a running bar; without one the watcher
    // and `reload` still have the queue.
    let commands = ipc::socket_path().and_then(|path| match ipc::Commands::listen(&path) {
        Ok(commands) => Some(commands),
        Err(e) => {
            log::warn!(
                "{}: {e}; `mdrv-bar toggle` will not reach this bar",
                path.display()
            );
            None
        }
    });
    let commands = commands.unwrap_or_default();
    let (watched, reloaded) = (commands.clone(), commands.clone());
    if config.watch {
        if let Some(path) = config_path {
            let watched_path = path.clone();
            config::watch(path, SETTLE, move |found| {
                let message = match &found {
                    Ok(config) => config.describe(),
                    Err(error) => format!("{error}; the bar keeps its settings"),
                };
                log::info!("{} changed: {message}", watched_path.display());
                watched.deliver(Item::Config(found.map(Arc::new).map_err(Arc::new)));
            });
        }
    }
    spawn(async move {
        loop {
            match commands.next().await {
                Item::Word(command) => match command {
                    // Never sent on the socket; the sender answers it
                    // itself.
                    Command::Check => {}
                    Command::Toggle => shown.set(!shown.get_untracked()),
                    Command::Show => shown.set(true),
                    Command::Hide => shown.set(false),
                    Command::Menu => {
                        if let Some(tray) = &command_tray {
                            modules::first_menu(tray, menus);
                        }
                    }
                    Command::Osk => {
                        if let Some(keyboard) = &command_osk {
                            keyboard.toggle();
                        }
                    }
                    Command::Emoji => {
                        if command_emoji.get() == Some(0) {
                            command_emoji.set(None);
                        } else {
                            command_emoji.set(Some(0));
                        }
                    }
                    Command::Control => {
                        if command_control.get() == Some(0) {
                            command_control.set(None);
                        } else {
                            command_control.set(Some(0));
                        }
                    }
                    Command::Top => side.set(Side::Top),
                    Command::Bottom => side.set(Side::Bottom),
                    Command::Left => side.set(Side::Left),
                    Command::Right => side.set(Side::Right),
                    Command::Flip => side.set(side.get_untracked().flip()),
                    Command::Reload => config::reload(reloaded.clone()),
                },
                Item::Config(found) => match found {
                    Ok(config) => {
                        side.set(config.side);
                        palette.set(config.colors);
                        parts.set(config.modules.clone());
                        bar_opacity.set(config.bar);
                        keyboard_opacity.set(config.keyboard);
                        locale.set(config.locale);
                        power_confirm.set(config.power_confirm);
                        log::info!("the bar's settings: {}", config.describe());
                    }
                    Err(error) => log::error!("{error}; the bar keeps its settings"),
                },
            }
        }
    });

    let displays = desktop_el::displays();
    // One strip per screen, built again when the screens or their
    // monitors change (a screen plugged in or out) or the strip's edge
    // does: each names its monitor. Only the monitors' names and focus are
    // read here, so a workspace's move does not build the windows again.
    // The edge is read (not tracked) only so a change rebuilds the
    // strip's window; its attributes and its content react on their own.
    let monitors = services.hypr.clone().map(|hypr| {
        computed(move || {
            hypr.monitors()
                .get()
                .iter()
                .map(|monitor| MonitorBrief {
                    name: SharedString::from(monitor.name.clone()),
                    focused: monitor.focused,
                })
                .collect::<Vec<_>>()
        })
    });
    let bars = dynamic(move || {
        let _rebuild = side.get();
        let _repaint = palette.get();
        let _reorder = parts.get();
        let monitors = monitors
            .as_ref()
            .map(|monitors| monitors.get())
            .unwrap_or_default();
        displays
            .iter()
            .enumerate()
            .flat_map(|(index, display)| {
                let monitor = monitor_of(&display.name, display.primary, &monitors);
                let tray_part = tray.clone().map(|tray| modules::TrayPart {
                    tray: tray.clone(),
                    menus,
                    display: index,
                    width: display.bounds.size.width.0,
                });
                let colors = palette.get_untracked();
                let menu = tray
                    .clone()
                    .map(|tray| modules::menu_window(tray, menus, display, index, side, &colors));
                let keyboard = services.osk.clone().map(|keyboard| {
                    osk::windows(
                        keyboard,
                        display,
                        index,
                        shown,
                        side,
                        keyboard_opacity,
                        locale,
                        &colors,
                    )
                });
                // The clock's element, which the date's and the calendar's
                // cards anchor to from their own windows.
                let clock_ref = element_ref();
                let mut windows = vec![bar_window(
                    display,
                    monitor,
                    &services,
                    tray_part,
                    shown,
                    mounted,
                    side,
                    bar_opacity,
                    palette,
                    parts,
                    clock_showing,
                    ws_showing,
                    emoji_showing,
                    control_showing,
                    clock_ref.clone(),
                    index,
                )];
                windows.extend(menu);
                windows.extend(keyboard.into_iter().flatten());
                windows.extend(modules::clock_popup_window(
                    clock_showing,
                    display,
                    index,
                    side,
                    locale,
                    clock_ref,
                    &colors,
                ));
                windows.push(modules::workspaces_popup_window(
                    ws_showing,
                    services.hypr.clone(),
                    display,
                    index,
                    side,
                    &colors,
                ));
                windows.push(modules::emoji_picker_window(
                    emoji_showing,
                    services.osk.clone(),
                    display,
                    index,
                    side,
                    locale,
                    emoji_recent,
                    &colors,
                ));
                windows.push(modules::control_window(
                    control_showing,
                    services.audio.clone(),
                    display,
                    index,
                    side,
                    power_confirm,
                    &colors,
                ));
                windows
            })
            .collect::<Vec<_>>()
    });

    view()
        .flex()
        .flex_col()
        .gap_3()
        .p_6()
        .w_full()
        .h_full()
        .bg(theme::colors::SURFACE)
        .child(ui::text::label("The bar", theme::colors::TEXT))
        .child(ui::text::label(
            "Its strip is a layer-shell window; this window stays hidden.",
            theme::colors::MUTED,
        ))
        .child(bars)
        .child(reveal(shown, side))
}

/// The sliver at the strip's edge of the screen (8 pt thick, end to end),
/// a press target when the strip is away. It stays open the whole session:
/// a window opened long after the app started never maps over layer shell
/// (it keeps committing without a buffer, and the compositor never
/// configures it into view), so only the strip's own window opens and
/// closes. It maps before the strip and sits under it: on Hyprland the
/// later-mapped surface of a layer is the upper one, so while the strip is
/// up the strip owns these presses. It follows the strip's edge.
fn reveal(shown: Signal<bool>, side: Signal<Side>) -> impl IntoElement {
    let (placed, sized) = (side, side);
    window_el()
        .id("reveal")
        .kind(WindowKind::Panel)
        // Both axes at the sliver's thickness: along the edge the anchor
        // turns the default into the screen's extent, across it GTK then
        // knows the width from the start instead of its own 200-pt floor,
        // which once stuck after a remap to a vertical edge.
        .default_size(nsh_core::geometry::size(
            nsh_core::geometry::px(REVEAL),
            nsh_core::geometry::px(REVEAL),
        ))
        .attributes(move || {
            let mut attributes = layer(placed.get().anchor());
            // A floor on both axes: after a remap onto a vertical edge
            // GTK keeps its 200-pt default width otherwise, because
            // nothing in the sliver tells it how wide it is.
            attributes.min_size = Some(Some(nsh_core::geometry::size(
                nsh_core::geometry::px(REVEAL),
                nsh_core::geometry::px(REVEAL),
            )));
            attributes
        })
        .open(true)
        .content(move || {
            // A nearly invisible wash: a window with nothing to paint never
            // gets a buffer to commit, and the compositor never maps it —
            // which once made the bar unrecoverable after hiding.
            let sliver = view()
                .on_press(move || {
                    if shown.get() {
                        return;
                    }
                    shown.set(true)
                })
                .bg(theme::bar(0.02));
            if sized.get().vertical() {
                sliver.w(px(REVEAL)).h_full()
            } else {
                sliver.w_full().h(px(REVEAL))
            }
        })
}

/// The strip's window on `display`'s screen, where `monitor` is the
/// compositor's name for that screen when it has one; along `side`'s
/// edge, its background `opacity` see-through.
fn bar_window(
    display: &Display,
    monitor: Option<&MonitorBrief>,
    services: &Services,
    tray: Option<modules::TrayPart>,
    shown: Signal<bool>,
    mounted: Signal<bool>,
    side: Signal<Side>,
    opacity: Signal<f32>,
    palette: Signal<Palette>,
    parts: Signal<Vec<Part>>,
    showing: modules::Showing,
    ws_showing: modules::WsShowing,
    emoji: Signal<Option<usize>>,
    control: Signal<Option<usize>>,
    clock: ElementRef,
    on_screen: usize,
) -> AnyElement {
    let monitor = monitor.map(|monitor| monitor.name.clone());
    let services = services.clone();
    let id = monitor
        .clone()
        .map(|name| format!("bar-{name}"))
        .unwrap_or_else(|| "bar".to_owned());
    let placed = side;
    window_el()
        .id(id)
        .kind(WindowKind::Panel)
        .display(display.id)
        .attributes(move || layer(placed.get().anchor()))
        .open(move || mounted.get())
        .content(move || {
            strip(
                monitor.clone(),
                services.clone(),
                tray.clone(),
                shown,
                mounted,
                side,
                opacity,
                palette,
                parts,
                showing,
                ws_showing,
                emoji,
                control,
                clock,
                on_screen,
            )
        })
        .into_element()
}

/// The strip on its monitor: a row along a horizontal edge, a column
/// along a vertical one. It arrives from past the screen's edge and
/// leaves toward it.
fn strip(
    monitor: Option<SharedString>,
    services: Services,
    tray: Option<modules::TrayPart>,
    shown: Signal<bool>,
    mounted: Signal<bool>,
    side: Signal<Side>,
    opacity: Signal<f32>,
    palette: Signal<Palette>,
    parts: Signal<Vec<Part>>,
    showing: modules::Showing,
    ws_showing: modules::WsShowing,
    emoji: Signal<Option<usize>>,
    control: Signal<Option<usize>>,
    clock: ElementRef,
    on_screen: usize,
) -> impl IntoElement {
    // The strip's way out past its edge, one way per edge: the window
    // opens with the strip there, and it slides in.
    let (away_x, away_y) = side.get_untracked().away();
    let x = animated_value(away_x);
    let y = animated_value(away_y);
    effect(move || {
        let (away_x, away_y) = side.get().away();
        if shown.get() {
            slide(&x, 0.0, theme::motion::SLIDE);
            slide(&y, 0.0, theme::motion::SLIDE);
        } else {
            let (x, y, mounted) = (x, y, mounted);
            spawn(async move {
                // One of the two is the way out; the other is nothing.
                let (gone_x, gone_y) = (
                    x.timing(away_x, theme::motion::SLIDE.duration_ms, Easing::EaseIn),
                    y.timing(away_y, theme::motion::SLIDE.duration_ms, Easing::EaseIn),
                );
                let (x_done, y_done) = (gone_x.await, gone_y.await);
                if x_done && y_done {
                    mounted.set(false);
                }
            });
        }
    });
    let vertical = side.get_untracked().vertical();
    let painted = opacity;
    // The palette of the moment: the windows are built again on a
    // reload, and the strip's pieces read their color from this copy.
    let colors = palette.get_untracked();
    let listed = parts.get_untracked();
    let strip = view()
        .relative()
        .select_none()
        .bg(move || colors.painted(painted.get()))
        .bind_translate_x(&x)
        .bind_translate_y(&y);
    let strip = if vertical {
        strip
            .w(px(theme::HEIGHT))
            .h_full()
            .flex_col()
            .items_center()
    } else {
        strip
            .w_full()
            .h(px(theme::HEIGHT))
            .flex_row()
            .items_center()
    };
    strip
        .child(modules::left(
            &listed,
            services.hypr.clone(),
            monitor,
            services.mpris.clone(),
            vertical,
            ws_showing,
            on_screen,
            &colors,
        ))
        .children(modules::center(
            &listed,
            services.hypr.clone(),
            vertical,
            &colors,
        ))
        .child(view().flex_1())
        .child(modules::right(
            &listed,
            move || shown.set(false),
            services.upower.clone(),
            tray,
            services.osk.clone(),
            vertical,
            side.get_untracked(),
            on_screen,
            showing,
            emoji,
            control,
            clock,
            &colors,
        ))
}

/// Moves `value` to `to` in the strip's time, or at once when the user
/// asks for less motion.
fn slide(value: &AnimatedValue, to: f32, timing: Timing) {
    if reduce_motion() {
        value.set(to);
    } else {
        value.timing(to, timing.duration_ms, timing.easing);
    }
}

#[cfg(test)]
mod tests {
    use std::{path::PathBuf, sync::OnceLock, time::Duration};

    use nsh_testing::Headless;

    use super::*;

    static PATH: OnceLock<PathBuf> = OnceLock::new();

    /// The strip's state as text, driven as the bar drives it: the words
    /// and the settings the engine thread is handed.
    #[component]
    fn Probe() -> impl IntoElement {
        let shown = signal(true);
        let side = signal(Side::Bottom);
        let commands = ipc::Commands::listen(PATH.get().unwrap()).unwrap();
        spawn(async move {
            loop {
                match commands.next().await {
                    Item::Word(Command::Toggle) => shown.set(!shown.get_untracked()),
                    Item::Word(Command::Show) => shown.set(true),
                    Item::Word(Command::Hide) => shown.set(false),
                    Item::Word(Command::Top) => side.set(Side::Top),
                    Item::Word(Command::Bottom) => side.set(Side::Bottom),
                    Item::Word(Command::Left) => side.set(Side::Left),
                    Item::Word(Command::Right) => side.set(Side::Right),
                    Item::Word(Command::Flip) => side.set(side.get_untracked().flip()),
                    Item::Config(Ok(config)) => side.set(config.side),
                    _ => {}
                }
            }
        });
        view().child(text(move || {
            let state = if shown.get() { "shown" } else { "hidden" };
            format!("{state} {}", side.get().name())
        }))
    }

    #[test]
    fn a_command_from_the_socket_reaches_the_engine_thread() {
        let dir = tempfile::TempDir::new().unwrap();
        PATH.set(dir.path().join("mdrv-bar.sock")).ok();
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            Probe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        assert!(app.shows("shown bottom"));

        ipc::send(PATH.get().unwrap(), Command::Hide).unwrap();
        app.wait_for_within("hidden bottom", Duration::from_secs(5))
            .unwrap();
        ipc::send(PATH.get().unwrap(), Command::Toggle).unwrap();
        app.wait_for_within("shown bottom", Duration::from_secs(5))
            .unwrap();
        ipc::send(PATH.get().unwrap(), Command::Top).unwrap();
        app.wait_for_within("shown top", Duration::from_secs(5))
            .unwrap();
        ipc::send(PATH.get().unwrap(), Command::Flip).unwrap();
        app.wait_for_within("shown bottom", Duration::from_secs(5))
            .unwrap();
        ipc::send(PATH.get().unwrap(), Command::Left).unwrap();
        app.wait_for_within("shown left", Duration::from_secs(5))
            .unwrap();
    }

    #[test]
    fn every_edge_moves_the_strip_its_own_way() {
        assert_eq!(Side::parse(" top "), Some(Side::Top));
        assert_eq!(Side::parse("middle"), None);
        for side in Side::ALL {
            assert_eq!(side.flip().flip(), side);
            assert_eq!(side.command().as_word(), side.name());
            let (x, y) = side.away();
            assert_eq!(side.vertical(), x != 0.0);
            assert_eq!(side.vertical(), y == 0.0);
            assert!([x, y].contains(&0.0));
        }
        assert!(!Side::Bottom.vertical());
        assert_eq!(Side::Left.flip(), Side::Right);
    }

    #[test]
    fn a_display_finds_its_monitor_by_the_connector_in_its_name() {
        let monitors: Vec<MonitorBrief> =
            serde_json::from_str::<Vec<nsh_hyprland::Monitor>>(nsh_hyprland::testing::MONITORS)
                .unwrap()
                .into_iter()
                .map(|monitor| MonitorBrief {
                    name: SharedString::from(monitor.name),
                    focused: monitor.focused,
                })
                .collect();
        let found = monitor_of("AU Optronics 0x222D (eDP-1)", false, &monitors);
        assert_eq!(found.map(|monitor| monitor.name.as_str()), Some("eDP-1"));
        let primary = monitor_of("Some Screen", true, &monitors);
        assert_eq!(primary.map(|monitor| monitor.name.as_str()), Some("eDP-1"));
        assert!(monitor_of("Some Screen", false, &monitors).is_none());
    }
}
