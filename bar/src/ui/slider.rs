//! A slider of a fraction: what a card's volume and brightness ride.

use std::rc::Rc;

use nsh_core::{AccessibilityActionDef, AccessibilityValue, prelude::*};

use super::theme::Palette;

fn action(name: &str) -> AccessibilityActionDef {
    AccessibilityActionDef {
        name: name.into(),
        label: None,
    }
}

/// How far a hand must travel before its press counts as a drag, not a
/// click: the twitch of a landing finger stays a click.
const DRAG: f32 = 3.0;

/// A rail a hand rides. A press only arms it: whether that press is a
/// drag is the hand's next word, and guessing at the press would move
/// the value before the hand means it. A hand that travels becomes a
/// drag, the fraction following the pointer; a hand that lets go where
/// it pressed leaves the value alone. While a hand is on it the slider
/// shows its own writes; without one it follows `truth` (what the daemon
/// says), when there is one. `change` speaks for every write, `commit`
/// for the hand letting go. Screen readers hear an adjustable control.
pub(crate) fn slider(
    value: Signal<f32>,
    truth: Option<Memo<f32>>,
    label: Option<SharedString>,
    change: impl Fn(f32) + 'static,
    commit: impl Fn() + 'static,
    colors: Palette,
) -> AnyElement {
    let rail = signal(Bounds::<Points>::default());
    let dragging = stored(false);
    // Where the hand pressed, until it either drags or lets go.
    let pressed: Stored<Option<Point<Points>>> = stored(None);

    effect(move || {
        if !dragging.get()
            && let Some(truth) = truth
        {
            value.set(truth.get().clamp(0.0, 1.0));
        }
    });

    // The fraction of the rail under a point: None while the rail has not
    // been measured — a guess of 0 would speak for the daemon.
    let at = {
        let rail = rail.read_only();
        move |location: Point<Points>| {
            let frame = rail.get_untracked();
            let width = frame.size.width.0;
            (width > 0.0)
                .then(|| (((location.x - frame.origin.x).0 / width).clamp(0.0, 1.0)) as f32)
        }
    };
    let at = Rc::new(at);
    let move_at = Rc::clone(&at);

    let (change, commit) = (Rc::new(change), Rc::new(commit));
    let move_change = Rc::clone(&change);
    let nudge_change = Rc::clone(&change);
    let release_commit = Rc::clone(&commit);
    let move_commit = Rc::clone(&commit);
    let nudge_commit = Rc::clone(&commit);

    let rail_view = view()
        .flex_1()
        .h(px(6.0))
        .rounded(px(3.0))
        .bg(colors.key)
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
                .bg(colors.selected),
        )
        .child(
            // The thumb at the fraction, a circle over its place.
            view()
                .absolute()
                .size(px(14.0))
                .rounded_full()
                .bg(colors.text)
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
            // Arming only: the value waits for the hand's next word.
            pressed.replace(Some(e.location));
            dragging.replace(false);
        })
        .on_responder_move(move |e: &ResponderEvent| {
            let Some(started) = pressed.get() else {
                return;
            };
            if (e.location.x.0 - started.x.0).abs() < DRAG {
                return;
            }
            dragging.replace(true);
            if let Some(at) = move_at(e.location) {
                value.set(at);
                move_change(at);
            }
        })
        .on_responder_release(move |_: &ResponderEvent| {
            let was_dragging = dragging.replace(false);
            pressed.replace(None);
            if was_dragging {
                // The drag's answer is already on its way; say the hand is done.
                release_commit();
            }
            // A bare press changes nothing: the value is where the hand
            // found it.
        })
        .on_responder_terminate(move |_: &ResponderEvent| {
            pressed.replace(None);
            if dragging.replace(false) {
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
                // The text-selection fields are the editors' channel to the
                // platform inputs (nsh 0.11), not app API: nothing here selects text.
                ..Default::default()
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
