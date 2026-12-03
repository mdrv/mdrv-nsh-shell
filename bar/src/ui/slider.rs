//! A slider of a fraction: what a card's volume and brightness ride.

use std::rc::Rc;

use nsh_core::{AccessibilityActionDef, AccessibilityValue, prelude::*};

use super::theme;

fn action(name: &str) -> AccessibilityActionDef {
    AccessibilityActionDef {
        name: name.into(),
        label: None,
    }
}

/// A rail a hand moves along: a press picks the fraction under it and a
/// drag goes on from there, touch screens too. While a hand is on it
/// the slider shows its own writes; without one it follows `truth`
/// (what the daemon says), when there is one. `change` speaks for every
/// move, `commit` for the hand letting go. Screen readers hear an
/// adjustable control.
pub(crate) fn slider(
    value: Signal<f32>,
    truth: Option<Memo<f32>>,
    label: Option<SharedString>,
    change: impl Fn(f32) + 'static,
    commit: impl Fn() + 'static,
) -> AnyElement {
    let rail = signal(Bounds::<Points>::default());
    let dragging = stored(false);
    let from: Stored<Option<f32>> = stored(None);

    effect(move || {
        if !dragging.get() {
            if let Some(truth) = truth {
                value.set(truth.get().clamp(0.0, 1.0));
            }
        }
    });

    let at = {
        let rail = rail.read_only();
        move |location: Point<Points>| {
            let frame = rail.get_untracked();
            let width = frame.size.width.0;
            if width <= 0.0 {
                return 0.0;
            }
            (((location.x - frame.origin.x).0 / width).clamp(0.0, 1.0)) as f32
        }
    };
    let at = Rc::new(at);
    let grant_at = Rc::clone(&at);

    let (change, commit) = (Rc::new(change), Rc::new(commit));
    let grant_change = Rc::clone(&change);
    let move_change = Rc::clone(&change);
    let nudge_change = Rc::clone(&change);
    let grant_commit = Rc::clone(&commit);
    let move_commit = Rc::clone(&commit);
    let nudge_commit = Rc::clone(&commit);

    let rail_view = view()
        .flex_1()
        .h(px(6.0))
        .rounded(px(3.0))
        .bg(theme::colors::KEY)
        .relative()
        .on_layout(move |frame: &Bounds<Points>| rail.set(*frame))
        .child(
            // What is filled, from the rail's start to the fraction.
            view()
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .bottom(px(0.0))
                .style_with(move |s| {
                    let value = value.get();
                    if value <= 0.0 {
                        s.hidden()
                    } else {
                        s.w(relative(value))
                    }
                })
                .rounded(px(3.0))
                .bg(theme::colors::SELECTED),
        )
        .child(
            // The thumb at the fraction, a circle over its place.
            view()
                .absolute()
                .size(px(14.0))
                .rounded_full()
                .bg(theme::colors::TEXT)
                .style_with(move |s| {
                    let frame = rail.get();
                    let x = value.get() * frame.size.width.0;
                    s.left(px(x))
                        .top(percentage(0.5))
                        .translate_x(relative(-0.5))
                        .translate_y(relative(-0.5))
                }),
        );
    view()
        .flex_1()
        .min_w(px(0.0))
        .claim_touches(TouchClaim::on_start().ask(|request: &ClaimRequest| request.claim()))
        .keep_touches(true)
        .on_responder_grant(move |e: &ResponderEvent| {
            let at = grant_at(e.location);
            from.replace(Some(at));
            dragging.replace(true);
            value.set(at);
            grant_change(at);
        })
        .on_responder_move(move |e: &ResponderEvent| {
            let Some(started) = from.get() else {
                return;
            };
            let width = rail.get_untracked().size.width.0;
            let delta = e.gesture.delta.x.0 as f32 / width.max(1.0);
            let at = (started + delta).clamp(0.0, 1.0);
            value.set(at);
            move_change(at);
        })
        .on_responder_release(move |_: &ResponderEvent| {
            if dragging.replace(false) {
                from.replace(None);
                grant_commit();
            }
        })
        .on_responder_terminate(move |_: &ResponderEvent| {
            if dragging.replace(false) {
                from.replace(None);
                move_commit();
            }
        })
        .accessible(true)
        .role(AccessibilityRole::Adjustable)
        .optional_label(label)
        .accessibility_value(move || {
            let now = value.get_untracked();
            Some(AccessibilityValue {
                min: Some(0.0),
                max: Some(1.0),
                now: Some(now),
                text: Some(format!("{}%", (now * 100.0) as u32).into()),
            })
        })
        .accessibility_actions(vec![action("increment"), action("decrement")])
        .on_accessibility_action(move |name: &str| {
            let by = match name {
                "increment" => 0.05,
                "decrement" => -0.05,
                _ => return,
            };
            let at = (value.get_untracked() + by).clamp(0.0, 1.0);
            value.set(at);
            nudge_change(at);
            nudge_commit();
        })
        .child(rail_view)
        .into_element()
}
