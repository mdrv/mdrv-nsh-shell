//! The workspaces of one monitor, in the compositor's order, with the
//! selection settling on the current one.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc, time::Duration};

use nsh_core::{
    desktop::{Display, WindowKind},
    element::{AnyElement, MouseEvent, SharedString, dynamic, effect, spawn, timer},
    prelude::*,
};
use nsh_hyprland::{Client, Hyprland, Workspace};

use super::{
    Side,
    ui::{self, bar_button, theme},
};
use crate::ui::theme::Palette;

/// Which screen's workspace the pointer is over, or nothing: the
/// signal behind the workspace's card.
pub(crate) type Showing = Signal<Option<(usize, i64)>>;

/// How far the card sits from the screen's edge, in points.
const INSET: f32 = 8.0;

/// A client chip's icon, in points.
const ICON: f32 = 20.0;

/// The workspaces of `monitor` on `hypr`: in a row along a horizontal
/// edge, in a column along a vertical one.
/// This screen's ordinary workspaces, the low ids first: the other
/// screens' stay behind, and the special ones are no buttons.
fn mine(all: &[Workspace], monitor: &str) -> Vec<Workspace> {
    let mut mine: Vec<Workspace> = all
        .iter()
        .filter(|w| w.monitor == monitor && !w.is_special())
        .cloned()
        .collect();
    mine.sort_by_key(|w| w.id);
    mine
}

pub(crate) fn workspaces(
    hypr: Hyprland,
    monitor: SharedString,
    vertical: bool,
    showing: Showing,
    on_screen: usize,
    palette: &Palette,
) -> AnyElement {
    let colors = *palette;
    let mine = computed({
        let hypr = hypr.clone();
        let monitor = monitor.clone();
        move || hypr.workspaces().with(|all| mine(all, monitor.as_str()))
    });
    let selected = computed({
        let hypr = hypr.clone();
        let monitor = monitor.clone();
        move || {
            hypr.monitors().with(|all| {
                all.iter()
                    .find(|m| m.name == monitor.as_str())
                    .map(|m| m.active_workspace.id)
            })
        }
    });

    // Where each button was laid out, by workspace id: the selection's
    // fill takes its place from there. Every button is a target along the
    // strip, so the fill is too, and only its place moves.
    let frames: Rc<RefCell<BTreeMap<i64, f32>>> = Rc::default();
    let laid = signal(0_u32);
    let fill = animated_value(0.0);
    let placed = stored(false);
    effect({
        let frames = frames.clone();
        move || {
            let Some(id) = selected.get() else {
                return;
            };
            let _ = laid.get();
            let Some(at) = frames.borrow().get(&id).copied() else {
                return;
            };
            // The first place is a jump: there is nothing to settle from.
            if placed.replace(true) && !reduce_motion() {
                fill.spring(at, theme::motion::SETTLE);
            } else {
                fill.set(at);
            }
        }
    });

    let buttons = dynamic(move || {
        mine.get()
            .into_iter()
            .map(|workspace| {
                let id = workspace.id;
                let name = SharedString::from(workspace.name.clone());
                let is_selected = computed(move || selected.get() == Some(id));
                let is_urgent = computed({
                    let hypr = hypr.clone();
                    move || hypr.state().is_urgent(id)
                });
                let frames = frames.clone();
                let cell = view().on_layout({
                    let frames = frames.clone();
                    move |frame: &Bounds<Points>| {
                        let at = if vertical {
                            frame.origin.y.0
                        } else {
                            frame.origin.x.0
                        };
                        frames.borrow_mut().insert(id, at);
                        laid.set(laid.get_untracked() + 1);
                    }
                });
                let cell = if vertical {
                    cell.w_full().h(px(theme::TARGET))
                } else {
                    cell.w(px(theme::TARGET)).h_full()
                };
                cell.child(
                    bar_button()
                        .colors(colors)
                        .selected(is_selected)
                        .vertical(vertical)
                        .accessibility_label(name.clone())
                        // The card of the workspace the pointer rests on
                        // opens here; it never closes on a leave, which
                        // a window opened over the strip fires falsely.
                        .on_mouse_enter({
                            let showing = showing.clone();
                            move |_: &MouseEvent| showing.set(Some((on_screen, id)))
                        })
                        .on_press({
                            let hypr = hypr.clone();
                            let name = name.clone();
                            move || {
                                let hypr = hypr.clone();
                                let name = name.clone();
                                spawn(async move {
                                    if let Err(e) = hypr.switch_workspace(&name).await {
                                        log::warn!("workspace {name}: {e}");
                                    }
                                });
                            }
                        })
                        .child(ui::text::label(name.clone(), move || {
                            if is_urgent.get() {
                                colors.urgent
                            } else if is_selected.get() {
                                colors.text
                            } else {
                                colors.muted
                            }
                        })),
                )
                .into_element()
            })
            .collect::<Vec<_>>()
    });

    let strip = if vertical {
        view().flex_col().items_center().relative().w_full()
    } else {
        view().flex_row().items_center().relative().h_full()
    };
    let highlight = view()
        .absolute()
        .rounded(px(theme::RADIUS))
        .bg(colors.selected)
        .pointer_events(PointerEvents::None);
    let highlight = if vertical {
        highlight
            .left(px(3.0))
            .right(px(3.0))
            .top(px(0.0))
            .h(px(theme::TARGET))
            .bind_translate_y(&fill)
    } else {
        highlight
            .top(px(3.0))
            .bottom(px(3.0))
            .left(px(0.0))
            .w(px(theme::TARGET))
            .bind_translate_x(&fill)
    };
    strip.child(highlight).child(buttons).into_element()
}

/// The card of the workspace the pointer rests on: the tray menus'
/// twin, the whole screen with a scrim, the clients of the workspace
/// in a card at the strip's end. A press on the scrim puts it away;
/// a press on a client focuses it. It puts itself away after a moment
/// on its own, since the pointer is the popup's while it shows.
pub(crate) fn popup_window(
    showing: Showing,
    hypr: Hyprland,
    display: &Display,
    index: usize,
    side: Signal<Side>,
    palette: &Palette,
) -> AnyElement {
    let colors = *palette;
    let width = display.bounds.size.width.0;
    let height = display.bounds.size.height.0;
    let (opened, placed, placed_side) = (showing.clone(), showing, side);

    // The card puts itself away a moment after it shows. The effect
    // arms the task whenever the card shows, whether or not the window
    // ever got to render: a card that never closes would keep its
    // views in the pick tree and take the strip's hover forever.
    effect({
        let placed = placed.clone();
        move || {
            if matches!(placed.get(), Some((screen, _)) if screen == index) {
                let placed = placed.clone();
                spawn(async move {
                    timer(Duration::from_secs(2)).await;
                    if matches!(placed.get(), Some((screen, _)) if screen == index) {
                        placed.set(None);
                    }
                });
            }
        }
    });

    nsh_core::element::desktop::window()
        .id(format!("ws-{index}"))
        .kind(WindowKind::Panel)
        .display(display.id)
        .default_size(nsh_core::geometry::size(px(width), px(height)))
        .attributes(crate::modules::tray::menu_layer())
        .open(move || opened.get().is_some_and(|(screen, _)| screen == index))
        .content(move || {
            // Nothing mounts while the card is away: a closed window's
            // views keep their place in the pick tree, and its scrim
            // would take the screen's presses forever.
            let hypr = hypr.clone();
            let scrim = placed.clone();
            dynamic(move || {
                if !matches!(placed.get(), Some((screen, _)) if screen == index) {
                    return None;
                }
                let scrim = scrim.clone();
                Some(
                    view()
                        .w_full()
                        .h_full()
                        .pointer_events(PointerEvents::BoxNone)
                        .child(crate::ui::scrim::dismiss(
                            placed_side.get(),
                            (width, height),
                            None,
                            move || scrim.set(None),
                        ))
                        .child(dynamic({
                            // The content runs per open; the card's dynamic can
                            // only borrow, so it takes its own copy.
                            let hypr = hypr.clone();
                            move || {
                                let (_, id) = placed.get()?;
                                let hypr = hypr.clone();
                                let rows = hypr.clients().with(|all| {
                                    let mut mine: Vec<&Client> = all
                                        .iter()
                                        .filter(|c| c.workspace.id == id && c.is_on_screen())
                                        .collect();
                                    // Same apps side by side: the row reads
                                    // as one program with its windows.
                                    mine.sort_by(|a, b| {
                                        a.class.cmp(&b.class).then_with(|| a.title.cmp(&b.title))
                                    });
                                    mine.into_iter()
                                        .map(|client| chip(hypr.clone(), client, colors))
                                        .collect::<Vec<_>>()
                                });
                                let card = view().absolute().child(card(
                                    rows,
                                    id,
                                    placed_side.get(),
                                    colors,
                                ));
                                Some(match placed_side.get() {
                                    Side::Top => card.top(px(theme::HEIGHT)).left(px(INSET)),
                                    Side::Left => card.left(px(theme::HEIGHT)).top(px(INSET)),
                                    Side::Right => card.right(px(theme::HEIGHT)).top(px(INSET)),
                                    Side::Bottom => card.bottom(px(theme::HEIGHT)).left(px(INSET)),
                                })
                            }
                        }))
                        .into_element(),
                )
            })
        })
        .into_element()
}

/// One window of the workspace: its app's icon, and a press that
/// brings it to the front. The icon speaks alone — the row of them is
/// the card's width — while a reader still hears the window's name.
fn chip(hypr: Hyprland, client: &Client, colors: Palette) -> nsh_core::element::AnyElement {
    let title = if client.title.is_empty() {
        client.class.clone()
    } else {
        client.title.clone()
    };
    let (chip_hypr, address) = (hypr.clone(), client.address.clone());
    view()
        .p(px(6.0))
        .rounded(px(theme::RADIUS))
        .label(title)
        .child(client_icon(client, colors))
        .on_press(move || {
            let hypr = chip_hypr.clone();
            let address = address.clone();
            spawn(async move {
                if let Err(e) = hypr
                    .dispatch(format!("focuswindow address:{address}"))
                    .await
                {
                    log::warn!("focus {address}: {e}");
                }
            });
        })
        .into_element()
}

/// The client's app icon from the icon theme, by its class, or its
/// first letter where the theme has nothing.
fn client_icon(client: &Client, colors: Palette) -> nsh_core::element::AnyElement {
    let size = nsh_core::geometry::size(px(ICON), px(ICON));
    // The image element rasters bitmaps, so an svg theme icon counts
    // as none and the initial stands in for it.
    let path = nsh_tray::model::theme_icon(client.class.trim(), None, 32)
        .or_else(|| nsh_tray::model::theme_icon(client.initial_class.trim(), None, 32))
        .filter(|path| path.extension().is_none_or(|extension| extension != "svg"));
    if let Some(path) = path {
        return image(
            nsh_core::element::ImageSrc::from(path.to_string_lossy().into_owned()).size(size),
        )
        .w(px(ICON))
        .h(px(ICON))
        .into_element();
    }
    let initial = client
        .class
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".to_owned());
    view()
        .w(px(ICON))
        .flex_row()
        .items_center()
        .justify_center()
        .child(ui::text::label(initial, colors.muted))
        .into_element()
}

/// The row of the workspace's apps, or a word where it has none: as
/// wide as its icons make it.
fn card(
    rows: Vec<nsh_core::element::AnyElement>,
    id: i64,
    _side: Side,
    colors: Palette,
) -> nsh_core::element::AnyElement {
    let mut card = view()
        .flex_row()
        .items_center()
        .gap(px(theme::GAP))
        .p(px(10.0))
        .rounded(px(theme::RADIUS))
        .bg(colors.surface)
        .border_1()
        .border_color(colors.border)
        .shadow_2xl();
    if rows.is_empty() {
        card = card.child(ui::text::label(
            format!("workspace {id} has no windows"),
            colors.muted,
        ));
    } else {
        card = card.children(rows);
    }
    card.into_element()
}

#[cfg(test)]
mod tests {
    use std::{
        path::PathBuf,
        sync::Mutex,
        time::{Duration, Instant},
    };

    use nsh_hyprland::{Workspace, testing::Compositor};
    use nsh_testing::Headless;

    use super::mine;
    use super::*;

    /// The sockets' directory the probe reads at its mount. A mutex, not
    /// a `OnceLock`: each fake compositor hands its own over.
    static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
    /// One fake compositor at a time: whichever test holds this also
    /// owns the directory above while its app mounts.
    static SOLO: Mutex<()> = Mutex::new(());
    const WAIT: Duration = Duration::from_secs(10);

    /// The compositor's answer, as its JSON says it.
    fn all() -> Vec<Workspace> {
        serde_json::from_str(
            r#"[
            {"id":3,"name":"3","monitor":"eDP-1","monitorID":0,"windows":1,"hasfullscreen":false,"ispersistent":false,"lastwindow":"","lastwindowtitle":"","type":"normal"},
            {"id":-99,"name":"special:3","monitor":"eDP-1","monitorID":0,"windows":1,"hasfullscreen":false,"ispersistent":false,"lastwindow":"","lastwindowtitle":"","type":"special"},
            {"id":2,"name":"2","monitor":"eDP-1","monitorID":0,"windows":1,"hasfullscreen":false,"ispersistent":false,"lastwindow":"","lastwindowtitle":"","type":"normal"},
            {"id":1,"name":"1","monitor":"DP-1","monitorID":1,"windows":1,"hasfullscreen":false,"ispersistent":false,"lastwindow":"","lastwindowtitle":"","type":"normal"},
            {"id":11,"name":"11","monitor":"eDP-1","monitorID":0,"windows":1,"hasfullscreen":false,"ispersistent":false,"lastwindow":"","lastwindowtitle":"","type":"normal"}
        ]"#,
        )
        .expect("the compositor's workspaces")
    }

    /// A compositor with two ordinary workspaces on the probe's screen.
    fn answers(command: &str) -> String {
        match command {
            "j/monitors" => r#"[{"id": 0, "name": "eDP-1", "focused": true, "width": 1920, "height": 1080, "scale": 1,
                 "activeWorkspace": {"id": 5, "name": "5"}}]"#
                .to_owned(),
            "j/workspaces" => r#"[
                 {"id": 5, "name": "5", "monitor": "eDP-1", "monitorID": 0, "windows": 1},
                 {"id": 9, "name": "9", "monitor": "eDP-1", "monitorID": 0, "windows": 0},
                 {"id": -99, "name": "special:notes", "type": "special", "monitor": "", "monitorID": -1}
             ]"#
            .to_owned(),
            "j/clients" => "[]".to_owned(),
            "j/activeworkspace" => r#"{"id": 5, "name": "5", "monitor": "eDP-1"}"#.to_owned(),
            "j/activewindow" => r#"{"address": "0x1", "mapped": true, "class": "kitty",
                 "title": "one", "workspace": {"id": 5, "name": "5"}, "monitor": 0}"#
                .to_owned(),
            command if command.starts_with("dispatch ") => "ok".to_owned(),
            _ => "no such command".to_owned(),
        }
    }

    /// The strip's own workspaces on one screen, as the bar mounts them.
    #[component]
    fn PressProbe() -> impl IntoElement {
        let dir = DIR.lock().unwrap().clone().unwrap();
        let sockets = nsh_hyprland::Sockets::in_dir(&dir);
        let hypr = Hyprland::to(sockets).unwrap();
        view()
            .relative()
            .w(px(360.0))
            .h(px(theme::HEIGHT))
            .child(workspaces(
                hypr,
                "eDP-1".into(),
                false,
                signal(None),
                0,
                &Palette::default(),
            ))
    }

    #[test]
    fn the_screen_keeps_its_own_ordinary_workspaces_in_order() {
        let all = all();
        let mine = mine(&all, "eDP-1");
        let ids: Vec<i64> = mine.iter().map(|w| w.id).collect();
        assert_eq!(ids, [2, 3, 11]);
    }

    #[test]
    fn a_workspace_button_switches_the_workspace() {
        let _solo = SOLO.lock().unwrap();
        let fake = Compositor::start(answers);
        *DIR.lock().unwrap() = Some(fake.dir().to_path_buf());
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            PressProbe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        app.wait_for_within("9", WAIT).unwrap();

        app.press("label:9").unwrap();
        let deadline = Instant::now() + WAIT;
        loop {
            let asked = fake.asked();
            if asked.iter().any(|command| command.contains("workspace 9")) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "no switch request; the compositor heard: {asked:?}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
