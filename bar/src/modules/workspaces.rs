//! The workspaces of one monitor, in the compositor's order, with the
//! selection settling on the current one.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use nsh_core::{element::AnyElement, prelude::*};
use nsh_hyprland::{Hyprland, Workspace};

use super::ui::{self, bar_button, theme};

/// The workspaces of `monitor` on `hypr`.
pub(crate) fn workspaces(hypr: Hyprland, monitor: SharedString) -> AnyElement {
    let mine = computed({
        let hypr = hypr.clone();
        let monitor = monitor.clone();
        move || {
            hypr.workspaces().with(|all| {
                let mut mine: Vec<Workspace> = all
                    .iter()
                    .filter(|w| w.monitor == monitor.as_str() && !w.is_special())
                    .cloned()
                    .collect();
                mine.sort_by_key(|w| w.id);
                mine
            })
        }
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
    // fill takes its place from there. Every button is a target wide, so
    // the fill is too, and only its place moves.
    let frames: Rc<RefCell<BTreeMap<i64, f32>>> = Rc::default();
    let laid = signal(0_u32);
    let fill_x = animated_value(0.0);
    let placed = stored(false);
    effect({
        let frames = frames.clone();
        move || {
            let Some(id) = selected.get() else {
                return;
            };
            let _ = laid.get();
            let Some(x) = frames.borrow().get(&id).copied() else {
                return;
            };
            // The first place is a jump: there is nothing to settle from.
            if placed.replace(true) && !reduce_motion() {
                fill_x.spring(x, theme::motion::SETTLE);
            } else {
                fill_x.set(x);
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
                view()
                    .w(px(theme::TARGET))
                    .h_full()
                    .on_layout({
                        move |frame: &Bounds<Points>| {
                            frames.borrow_mut().insert(id, frame.origin.x.0);
                            laid.set(laid.get_untracked() + 1);
                        }
                    })
                    .child(
                        bar_button()
                            .selected(is_selected)
                            .accessibility_label(name.clone())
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
                                    theme::colors::URGENT
                                } else if is_selected.get() {
                                    theme::colors::TEXT
                                } else {
                                    theme::colors::MUTED
                                }
                            })),
                    )
                    .into_element()
            })
            .collect::<Vec<_>>()
    });

    view()
        .flex_row()
        .items_center()
        .relative()
        .h_full()
        .child(
            view()
                .absolute()
                .top(px(3.0))
                .bottom(px(3.0))
                .left(px(0.0))
                .w(px(theme::TARGET))
                .rounded(px(theme::RADIUS))
                .bg(theme::colors::SELECTED)
                .pointer_events(PointerEvents::None)
                .bind_translate_x(&fill_x),
        )
        .child(buttons)
        .into_element()
}
