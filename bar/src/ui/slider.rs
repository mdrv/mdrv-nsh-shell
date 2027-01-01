//! A slider of a fraction: what a card's volume and brightness ride.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};

use nsh_core::{AccessibilityActionDef, AccessibilityValue, prelude::*};

use super::theme::Palette;

/// The live grab of whichever rail a hand rides, and whether it has
/// become a drag yet. Kept OUT of the render scope on purpose: the card
/// re-renders while a hand is on it (the daemon's echo of the very
/// volume the hand is writing re-creates the row), and render-scoped
/// state would be re-created under the gesture — the hand goes deaf
/// mid-drag.
struct Ride {
    /// The hand's surface x where it grabbed.
    page_x: f32,
    /// The value the hand found — or was dropped on by its click.
    value: f32,
    /// The rail width it grabbed on: a mid-drag reflow must not rescale
    /// the hand's travel.
    width: f32,
    /// The grab's click moved the value (every press is a click: the
    /// value jumps to where the hand landed).
    spoke: bool,
    /// The grab became a drag (past the twitch threshold).
    dragging: bool,
}

/// Each rail's ride, keyed by its label — the one identity a re-render
/// keeps. A rewrite under the hand hands the grab to the rebuilt
/// instance intact; distinct labels keep distinct rails from sharing.
fn rides() -> &'static Mutex<HashMap<Option<String>, Ride>> {
    static RIDES: OnceLock<Mutex<HashMap<Option<String>, Ride>>> = OnceLock::new();
    RIDES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn action(name: &str) -> AccessibilityActionDef {
    AccessibilityActionDef {
        name: name.into(),
        label: None,
    }
}

/// How far a hand must travel before its press counts as a drag, not a
/// click: the twitch of a landing finger stays a click.
const DRAG: f32 = 3.0;

/// A rail a hand rides. A press is already a word: the value jumps to
/// where the hand landed and `change` speaks at once — a hand that then
/// travels rides from there, by the raw surface distance (`page`), not
/// the framework's view-local mapping of later events, which can wobble
/// while the card re-lays-out under a live gesture. A hand that lets go
/// where it pressed leaves the value at its click. While a hand is on it
/// the slider shows its own writes; without one it follows `truth` (what
/// the daemon says), when there is one. `change` speaks for every write,
/// `commit` for the hand letting go. Screen readers hear an adjustable
/// control.
pub(crate) fn slider(
    value: Signal<f32>,
    truth: Option<Memo<f32>>,
    label: Option<SharedString>,
    change: impl Fn(f32) + 'static,
    commit: impl Fn() + 'static,
    colors: Palette,
) -> AnyElement {
    let rail = signal(Bounds::<Points>::default());
    // The ride rides on this rail's label: the identity that survives
    // the card's re-renders.
    let ride_key = label.clone().map(|l| l.to_string());
    let truth_key = ride_key.clone();
    let grant_key = ride_key.clone();
    let move_key = ride_key.clone();
    let release_key = ride_key.clone();
    let terminate_key = ride_key;

    effect(move || {
        if !rides()
            .lock()
            .unwrap()
            .get(&truth_key)
            .is_some_and(|r| r.dragging)
            && let Some(truth) = truth
        {
            value.set(truth.get().clamp(0.0, 1.0));
        }
    });

    let (change, commit) = (Rc::new(change), Rc::new(commit));
    let grant_change = Rc::clone(&change);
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
        // Paint only: a press must land on the slider's own box, whose
        // geometry the value never moves — the rail and its fill and
        // thumb are all painted BY the value.
        .pointer_events(PointerEvents::BoxNone)
        .on_layout(move |frame: &Bounds<Points>| rail.set(*frame))
        .child(
            // What is filled, from the rail's start to the fraction.
            view()
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .bottom(px(0.0))
                .pointer_events(PointerEvents::BoxNone)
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
                .pointer_events(PointerEvents::BoxNone)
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
            // The click: the value jumps to where the hand landed, from
            // the press's view-local place on the rail. That mapping is
            // safe now because the fill and thumb take no pointers (the
            // press always lands on this box): they are painted BY the
            // value, so mapping through them would move under the very
            // writes the jump causes. The jump speaks at once, and arms
            // as the grab a following drag rides on.
            let frame = rail.get_untracked();
            let width = frame.size.width.0;
            let at = (width > 1.0)
                .then(|| (((e.location.x.0 - frame.origin.x.0) / width).clamp(0.0, 1.0)) as f32);
            let value_at = at.unwrap_or_else(|| value.get_untracked());
            rides().lock().unwrap().insert(
                grant_key.clone(),
                Ride {
                    page_x: e.page.x.0,
                    value: value_at,
                    width,
                    spoke: at.is_some(),
                    dragging: false,
                },
            );
            if let Some(at) = at {
                value.set(at);
                grant_change(at);
            }
        })
        .on_responder_move(move |e: &ResponderEvent| {
            // The hand's surface travel from its grab, not its place on
            // the rail: immune to the re-lays-out the live writes cause.
            let (value_at_grab, width, gone) = {
                let mut r = rides().lock().unwrap();
                let Some(ride) = r.get_mut(&move_key) else {
                    return;
                };
                let gone = e.page.x.0 - ride.page_x;
                if gone.abs() < DRAG {
                    return;
                }
                ride.dragging = true;
                (ride.value, ride.width, gone)
            };
            if width <= 1.0 {
                // The rail was never measured; a guess would shout to
                // the daemon.
                return;
            }
            let at = (value_at_grab + gone / width).clamp(0.0, 1.0);
            value.set(at);
            move_change(at);
        })
        .on_responder_release(move |_: &ResponderEvent| {
            let was = rides().lock().unwrap().remove(&release_key);
            if was.is_some_and(|ride| ride.dragging || ride.spoke) {
                // The click's or the drag's answer is already on its
                // way; say the hand is done.
                release_commit();
            }
        })
        .on_responder_terminate(move |_: &ResponderEvent| {
            let was = rides().lock().unwrap().remove(&terminate_key);
            if was.is_some_and(|ride| ride.dragging || ride.spoke) {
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

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, OnceLock};

    use nsh_testing::{DragOptions, Headless, TouchAction, TouchPointer};

    use super::*;

    // The tests run in parallel: every probe owns its statics (what its
    // slider heard, the frame its rail measured) so none hears another's
    // hand, and every label is distinct so the rides never share a key.

    fn heard_drag() -> &'static Mutex<Vec<f32>> {
        static HEARD: OnceLock<Mutex<Vec<f32>>> = OnceLock::new();
        HEARD.get_or_init(|| Mutex::new(Vec::new()))
    }

    fn heard_back() -> &'static Mutex<Vec<f32>> {
        static HEARD: OnceLock<Mutex<Vec<f32>>> = OnceLock::new();
        HEARD.get_or_init(|| Mutex::new(Vec::new()))
    }

    fn heard_echo() -> &'static Mutex<Vec<f32>> {
        static HEARD: OnceLock<Mutex<Vec<f32>>> = OnceLock::new();
        HEARD.get_or_init(|| Mutex::new(Vec::new()))
    }

    fn heard_click() -> &'static Mutex<Vec<f32>> {
        static HEARD: OnceLock<Mutex<Vec<f32>>> = OnceLock::new();
        HEARD.get_or_init(|| Mutex::new(Vec::new()))
    }

    fn frame_drag() -> &'static Mutex<Option<Bounds<Points>>> {
        static FRAME: OnceLock<Mutex<Option<Bounds<Points>>>> = OnceLock::new();
        FRAME.get_or_init(|| Mutex::new(None))
    }

    fn frame_back() -> &'static Mutex<Option<Bounds<Points>>> {
        static FRAME: OnceLock<Mutex<Option<Bounds<Points>>>> = OnceLock::new();
        FRAME.get_or_init(|| Mutex::new(None))
    }

    fn frame_click() -> &'static Mutex<Option<Bounds<Points>>> {
        static FRAME: OnceLock<Mutex<Option<Bounds<Points>>>> = OnceLock::new();
        FRAME.get_or_init(|| Mutex::new(None))
    }

    /// The slider laid out far from the surface's origin, as the control
    /// card's rails are at the strip's far end: a frame that drifts with
    /// the window's place would break the hand's arithmetic there.
    #[component]
    fn FarProbe() -> impl IntoElement {
        let value = signal(0.5);
        let frame = frame_drag();
        view().w(px(1600.0)).child(
            view()
                .on_layout(move |b: &Bounds<Points>| *frame.lock().unwrap() = Some(*b))
                .child(slider(
                    value,
                    None,
                    Some("FarProbe".into()),
                    move |at| heard_drag().lock().unwrap().push(at),
                    || {},
                    Palette::default(),
                )),
        )
    }

    /// A second far rail for the reversal test: its own statics and
    /// label keep the parallel drag test's hand out of its hearing.
    #[component]
    fn BackProbe() -> impl IntoElement {
        let value = signal(0.5);
        let frame = frame_back();
        view().w(px(1600.0)).child(
            view()
                .on_layout(move |b: &Bounds<Points>| *frame.lock().unwrap() = Some(*b))
                .child(slider(
                    value,
                    None,
                    Some("BackProbe".into()),
                    move |at| heard_back().lock().unwrap().push(at),
                    || {},
                    Palette::default(),
                )),
        )
    }

    #[test]
    fn a_drag_moves_the_value_with_the_hand() {
        heard_drag().lock().unwrap().clear();
        frame_drag().lock().unwrap().take();
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            FarProbe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        let frame = frame_drag().lock().unwrap().unwrap();
        assert!(
            frame.origin.x.0 < 60.0,
            "the rail's frame should be in its parent's space (x ≈ 0), got {frame:?} — \
             a surface-space frame would pin the hand's fraction to 0"
        );
        app.drag(
            "label:FarProbe",
            point(px(200.0), px(0.0)),
            DragOptions::default(),
        )
        .unwrap();
        let spoken = heard_drag().lock().unwrap().clone();
        // The finger lands at the rail's middle — the click speaks for it
        // — and then carries the value 200 points rightwards from there.
        let mid = (frame.size.width.0 / 2.0 - frame.origin.x.0) / frame.size.width.0;
        let first = spoken.first().copied().unwrap_or(1.0);
        let last = spoken.last().copied().unwrap_or(1.0);
        assert!(
            (first - mid as f32).abs() < 0.02
                && (last - (mid as f32 + 200.0 / frame.size.width.0 as f32)).abs() < 0.03,
            "a click should land the value at the hand and the drag carry it \
             200 points on (mid={mid}), first={first} last={last}, heard {spoken:?}"
        );
    }

    /// One gesture, out and back: down mid-rail, right, then a reversal
    /// leftwards past where it pressed. The value must follow both ways.
    fn out_and_back(app: &mut Headless, target: &str, heard: &'static Mutex<Vec<f32>>) -> Vec<f32> {
        let gesture = TouchPointer::new(
            1,
            vec![
                TouchAction::Down {
                    target: target.into(),
                    position: Some(point(px(100.0), px(3.0))),
                },
                TouchAction::Move {
                    position: point(px(130.0), px(3.0)),
                },
                TouchAction::Move {
                    position: point(px(160.0), px(3.0)),
                },
                TouchAction::Move {
                    position: point(px(120.0), px(3.0)),
                },
                TouchAction::Move {
                    position: point(px(70.0), px(3.0)),
                },
                TouchAction::Up,
            ],
        );
        app.touch(&[gesture]).unwrap();
        heard.lock().unwrap().clone()
    }

    #[test]
    fn a_reversal_carries_the_value_back() {
        heard_back().lock().unwrap().clear();
        frame_back().lock().unwrap().take();
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            BackProbe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        let frame = frame_back().lock().unwrap().unwrap();
        let width = frame.size.width.0;
        let at_page = |page: f32| (((page - frame.origin.x.0) / width).clamp(0.0, 1.0)) as f32;
        let spoken = out_and_back(&mut app, "label:BackProbe", heard_back());
        // The tap at 100 lands the value there; the hand then rides to
        // 160, and back to 70.
        let first = spoken.first().copied().unwrap_or(1.0);
        assert!(
            (first - at_page(100.0)).abs() < 0.02,
            "the tap should land the value where it pressed ({:0.3}), spoke {first}",
            at_page(100.0)
        );
        assert!(
            spoken.iter().any(|at| (*at - at_page(160.0)).abs() < 0.02),
            "the rightward leg should reach {:0.3}, heard {spoken:?}",
            at_page(160.0)
        );
        let last = spoken.last().copied().unwrap_or(1.0);
        assert!(
            spoken.len() >= 5 && (last - at_page(70.0)).abs() < 0.02,
            "every move should be heard and the reversal carry the value back to ≈{:0.3}, \
             last={last} heard {spoken:?}",
            at_page(70.0)
        );
    }

    /// The real card re-renders while a hand drags (a sink's volume
    /// round-trips from the daemon, and the card's body hears the sink
    /// list): a rewrite mid-gesture must leave the live hand heard.
    #[component]
    fn EchoProbe() -> impl IntoElement {
        let value = signal(0.5);
        let noise = signal(0.0_f32);
        // Reading the write in the body subscribes the component: every
        // change re-renders it, re-registering its responders, mid-drag.
        let height = noise.get();
        let change = move |at: f32| {
            heard_echo().lock().unwrap().push(at);
            noise.set(at);
        };
        view()
            .flex_col()
            .w(px(300.0))
            .child(slider(
                value,
                None,
                Some("EchoProbe".into()),
                change,
                || {},
                Palette::default(),
            ))
            .child(view().h(px(height + 2.0)))
    }

    #[test]
    fn a_rewrite_mid_drag_keeps_the_hand_heard() {
        heard_echo().lock().unwrap().clear();
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            EchoProbe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        let spoken = out_and_back(&mut app, "label:EchoProbe", heard_echo());
        let last = spoken.last().copied().unwrap_or(1.0);
        assert!(
            spoken.len() >= 4 && spoken.iter().any(|at| *at > 0.53) && last < 0.5,
            "every move should stay heard through the re-renders the hand's \
             writes cause, and the value ride back below its grab (last={last}), \
             heard {spoken:?}"
        );
    }

    /// A third far rail for the tap test: its own statics and label keep
    /// the parallel drags' hands out of its hearing.
    #[component]
    fn ClickProbe() -> impl IntoElement {
        let value = signal(0.5);
        let frame = frame_click();
        view().w(px(1600.0)).child(
            view()
                .on_layout(move |b: &Bounds<Points>| *frame.lock().unwrap() = Some(*b))
                .child(slider(
                    value,
                    None,
                    Some("ClickProbe".into()),
                    move |at| heard_click().lock().unwrap().push(at),
                    || {},
                    Palette::default(),
                )),
        )
    }

    #[test]
    fn a_tap_jumps_the_value_to_where_it_landed() {
        heard_click().lock().unwrap().clear();
        frame_click().lock().unwrap().take();
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            ClickProbe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        let frame = frame_click().lock().unwrap().unwrap();
        let expected = (((400.0 - frame.origin.x.0) / frame.size.width.0).clamp(0.0, 1.0)) as f32;
        let gesture = TouchPointer::new(
            1,
            vec![
                TouchAction::Down {
                    target: "label:ClickProbe".into(),
                    position: Some(point(px(400.0), px(3.0))),
                },
                TouchAction::Up,
            ],
        );
        app.touch(&[gesture]).unwrap();
        let spoken = heard_click().lock().unwrap().clone();
        assert!(
            spoken == vec![expected],
            "a tap should jump the value to where it landed ({expected}) and \
             speak just that, heard {spoken:?}"
        );
    }
}
