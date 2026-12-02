//! The bar's windows: a strip along the bottom edge of every screen, the
//! sliver that brings a hidden strip back, and the on-screen keyboard
//! ([`osk`]) above the strip. The strip keeps no room for itself
//! (`exclusiveZone: none`), as the QuickShell bar did: windows go under it
//! and the compositor's gaps keep them clear of it. The keyboard does keep
//! room, so the windows move up for it.
//!
//! `mdrv-bar toggle` hides and shows the strip from a compositor key
//! binding (the command socket), `super+b` does the same where the
//! desktop's global shortcuts take it ([`TOGGLE`]), and the strip's last
//! button hides it. `mdrv-bar osk` and the strip's keyboard button show
//! the keyboard and hide it.

use nsh_core::{
    desktop::{
        Display, WindowAnchor, WindowAttributes, WindowExclusiveZone, WindowKind,
        WindowLayerKeyboard,
    },
    element::{SharedString, desktop as desktop_el, desktop::window as window_el},
    prelude::*,
};
use nsh_hyprland::Hyprland;
use nsh_mpris::Mpris;
use nsh_osk::Osk;
use nsh_upower::Upower;

use crate::{
    ipc::{self, Command},
    modules, osk,
    ui::{self, theme},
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
}

impl std::fmt::Debug for Services {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Services")
            .field("hypr", &self.hypr.is_some())
            .field("mpris", &self.mpris.is_some())
            .field("upower", &self.upower.is_some())
            .field("osk", &self.osk.is_some())
            .finish()
    }
}

/// The keystroke that shows or hides the strip where the desktop's global
/// shortcuts take it.
pub(crate) const TOGGLE: &str = "super+b";

/// The sliver's height: a finger's edge at the bottom of the screen.
const REVEAL: f32 = 8.0;

/// The bottom edge, end to end.
const BOTTOM: WindowAnchor = WindowAnchor::FullBottom;

/// Layer attributes for a window along `anchor` with no margin, no room
/// kept for it, no keyboard, and the content's colored views shaping it.
pub(crate) fn layer(anchor: WindowAnchor) -> WindowAttributes {
    let mut attributes = WindowAttributes::default();
    attributes.screen_anchor = Some(Some(anchor));
    attributes.screen_margin = Some(Some(size(px(0.0), px(0.0))));
    attributes.exclusive_zone = Some(WindowExclusiveZone::None);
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
    };
    let command_tray = tray.clone();
    let command_osk = services.osk.clone();
    // What the user wants, and whether the strip's window is up: the
    // strip slides out before its window goes.
    let shown = signal(true);
    let mounted = signal(false);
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
    if let Some(commands) = commands {
        spawn(async move {
            loop {
                match commands.next().await {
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
                }
            }
        });
    }

    let displays = desktop_el::displays();
    // One strip per screen, built again when the screens or their
    // monitors change (a screen plugged in or out): each names its
    // monitor. Only the monitors' names and focus are read here, so a
    // workspace's move does not build the windows again.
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
                let menu = tray
                    .clone()
                    .map(|tray| modules::menu_window(tray, menus, display, index));
                let keyboard = services
                    .osk
                    .clone()
                    .map(|keyboard| osk::window(keyboard, display, index, shown));
                let mut windows = vec![bar_window(
                    display, monitor, &services, tray_part, shown, mounted,
                )];
                windows.extend(menu);
                windows.extend(keyboard);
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
        .child(reveal(shown))
}

/// The 8 pt sliver at the screen's bottom edge, a press target when the
/// strip is away. It stays open the whole session: a window opened long
/// after the app started never maps over layer shell (it keeps committing
/// without a buffer, and the compositor never configures it into view),
/// so only the strip's own window opens and closes. It maps before the
/// strip and sits under it: on Hyprland the later-mapped surface of a
/// layer is the upper one, so while the strip is up the strip owns these
/// presses.
fn reveal(shown: Signal<bool>) -> impl IntoElement {
    window_el()
        .id("reveal")
        .kind(WindowKind::Panel)
        .attributes(layer(BOTTOM))
        .open(true)
        .content(move || {
            view().w_full().h(px(REVEAL)).on_press(move || {
                if shown.get() {
                    return;
                }
                shown.set(true)
            })
        })
}

/// The strip's window on `display`'s screen, where `monitor` is the
/// compositor's name for that screen when it has one.
fn bar_window(
    display: &Display,
    monitor: Option<&MonitorBrief>,
    services: &Services,
    tray: Option<modules::TrayPart>,
    shown: Signal<bool>,
    mounted: Signal<bool>,
) -> AnyElement {
    let monitor = monitor.map(|monitor| monitor.name.clone());
    let services = services.clone();
    let id = monitor
        .clone()
        .map(|name| format!("bar-{name}"))
        .unwrap_or_else(|| "bar".to_owned());
    window_el()
        .id(id)
        .kind(WindowKind::Panel)
        .display(display.id)
        .attributes(layer(BOTTOM))
        .open(move || mounted.get())
        .content(move || {
            strip(
                monitor.clone(),
                services.clone(),
                tray.clone(),
                shown,
                mounted,
            )
        })
        .into_element()
}

/// The strip on its monitor: it arrives from below the screen's edge and
/// leaves toward it.
fn strip(
    monitor: Option<SharedString>,
    services: Services,
    tray: Option<modules::TrayPart>,
    shown: Signal<bool>,
    mounted: Signal<bool>,
) -> impl IntoElement {
    let y = animated_value(theme::HEIGHT);
    effect(move || {
        if shown.get() {
            slide(&y, 0.0, theme::motion::SLIDE);
        } else {
            let y = y;
            let mounted = mounted;
            spawn(async move {
                if y.timing(
                    theme::HEIGHT,
                    theme::motion::SLIDE.duration_ms,
                    Easing::EaseIn,
                )
                .await
                {
                    mounted.set(false);
                }
            });
        }
    });
    view()
        .relative()
        .w_full()
        .h(px(theme::HEIGHT))
        .flex_row()
        .items_center()
        .bg(theme::colors::BAR)
        .select_none()
        .bind_translate_y(&y)
        .child(modules::left(
            services.hypr.clone(),
            monitor,
            services.mpris.clone(),
        ))
        .child(modules::center(services.hypr.clone()))
        .child(view().flex_1())
        .child(modules::right(
            move || shown.set(false),
            services.upower.clone(),
            tray,
            services.osk.clone(),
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

    /// The strip's state as text, driven as the bar drives it.
    #[component]
    fn Probe() -> impl IntoElement {
        let shown = signal(true);
        let commands = ipc::Commands::listen(PATH.get().unwrap()).unwrap();
        spawn(async move {
            loop {
                match commands.next().await {
                    Command::Toggle => shown.set(!shown.get_untracked()),
                    Command::Show => shown.set(true),
                    Command::Hide => shown.set(false),
                    Command::Menu | Command::Osk => {}
                }
            }
        });
        view().child(text(move || if shown.get() { "shown" } else { "hidden" }))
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
        assert!(app.shows("shown"));

        ipc::send(PATH.get().unwrap(), Command::Hide).unwrap();
        app.wait_for_within("hidden", Duration::from_secs(5))
            .unwrap();
        ipc::send(PATH.get().unwrap(), Command::Toggle).unwrap();
        app.wait_for_within("shown", Duration::from_secs(5))
            .unwrap();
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
