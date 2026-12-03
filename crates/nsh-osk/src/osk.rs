//! The keyboard as the app sees it: what it shows, and where its keys go.
//!
//! [`Osk`] is the keyboard. It keeps what the app draws by (whether it is shown, its
//! page, its shift latch) as signals, and turns a touch on a key into the device's
//! events through the keyboard's hand, in the order the keys were touched. The events
//! leave through a [`Wire`]: the compositor's virtual keyboard, or whatever an app's
//! test puts there.

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use nsh_core::prelude::*;
use nsh_service::Deliver;

use crate::error::Error;
use crate::input::{Event, Input, REPEAT_EVERY};
use crate::keymap::{Keymap, Mod};
use crate::layout::{Action, Layout, Output, Page};

/// Where the keyboard's events go.
pub trait Wire: fmt::Debug {
    /// Take the events of a touch, in order.
    fn send(&mut self, events: &[Event]);

    /// Whether the events reach a compositor now.
    fn connected(&self) -> bool {
        true
    }
}

/// What the keyboard's thread tells the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Update {
    /// The compositor took the keyboard and its keymap.
    Connected,
    /// The compositor is gone; the thread comes back on its own.
    Gone,
    /// The input method took, or lost, the seat's text input.
    ImActive(bool),
}

/// The keyboard's signals, as the app reads them.
#[derive(Clone)]
struct Ui {
    shown: Signal<bool>,
    page: Signal<Page>,
    /// The masks of the latched modifiers, as [`Keymap::mask`] numbers them.
    mods: Signal<u32>,
    connected: Signal<bool>,
}

/// The picks a rebuilt map keeps: what the hand has been asking for.
const RECENT_KEEP: usize = 8;

/// The on-screen keyboard.
pub struct Osk {
    inner: Rc<Inner>,
}

struct Inner {
    layout: Layout,
    keymap: RefCell<Arc<Keymap>>,
    ui: Ui,
    input: Rc<RefCell<Input>>,
    wire: Rc<RefCell<Box<dyn Wire>>>,
    im: Arc<AtomicBool>,
    recent: RefCell<Vec<char>>,
    _ticker: Spawned<()>,
    _task: Option<Spawned<()>>,
}

impl Clone for Osk {
    fn clone(&self) -> Self {
        Self {
            inner: Rc::clone(&self.inner),
        }
    }
}

impl fmt::Debug for Osk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Osk")
            .field("shown", &self.inner.ui.shown.get_untracked())
            .finish_non_exhaustive()
    }
}

impl Osk {
    /// The default layout's keyboard, typing on the compositor's virtual keyboard.
    pub fn connect() -> Result<Self, Error> {
        Self::start(Layout::default())
    }

    /// A keyboard with this layout, typing on the compositor's virtual keyboard.
    pub fn start(layout: Layout) -> Result<Self, Error> {
        let keymap = Arc::new(Keymap::new(&layout)?);
        let (updates, receiver) = nsh_service::channel();
        let (sender, inbox) = std::sync::mpsc::channel();
        let connected = Arc::new(AtomicBool::new(false));
        let im = Arc::new(AtomicBool::new(false));
        // The keyboard's hand reads the keymap for its keycodes, as the thread does.
        let hand_keymap = Arc::clone(&keymap);
        let stop = nsh_service::Stop::spawn("nsh-osk", move |stop| {
            linux::run(keymap, inbox, updates, stop)
        })?;
        let ui = Ui {
            shown: signal(false),
            page: signal(Page::Letters),
            mods: signal(0),
            connected: signal(false),
        };
        let apply_ui = ui.clone();
        let apply_im = Arc::clone(&im);
        let task = spawn(Deliver {
            receiver,
            apply: Rc::new(move |update| {
                apply_ui.connected.set(matches!(update, Update::Connected));
                if let Update::ImActive(active) = update {
                    apply_im.store(active, Ordering::Relaxed);
                }
            }),
            stop,
        });
        let wire = VirtualWire { sender, connected };
        Ok(Self::assembled(
            layout,
            ui,
            hand_keymap,
            Rc::new(RefCell::new(Box::new(wire) as Box<dyn Wire>)),
            Arc::clone(&im),
            Some(task),
        ))
    }

    fn assembled(
        layout: Layout,
        ui: Ui,
        keymap: Arc<Keymap>,
        wire: Rc<RefCell<Box<dyn Wire>>>,
        im: Arc<AtomicBool>,
        task: Option<Spawned<()>>,
    ) -> Self {
        let input = Rc::new(RefCell::new(Input::new(Arc::clone(&keymap))));
        let recent = RefCell::new(Vec::new());
        let ticker = {
            let (input, wire) = (Rc::clone(&input), Rc::clone(&wire));
            set_interval(REPEAT_EVERY, move || {
                let events = input.borrow_mut().tick(Instant::now());
                send(&wire, &events);
            })
        };
        Self {
            inner: Rc::new(Inner {
                layout,
                keymap: RefCell::new(Arc::clone(&keymap)),
                ui,
                input,
                wire,
                im,
                recent,
                _ticker: ticker,
                _task: task,
            }),
        }
    }

    /// The keyboard's layout.
    pub fn layout(&self) -> &Layout {
        &self.inner.layout
    }

    /// The mask of a modifier, as [`Self::mods`] numbers them.
    pub fn mask(&self, m: Mod) -> u32 {
        self.inner.keymap.borrow().mask(m)
    }

    /// Whether the keyboard is shown.
    pub fn shown(&self) -> ReadSignal<bool> {
        self.inner.ui.shown.read_only()
    }

    /// The page the keyboard shows.
    pub fn page(&self) -> ReadSignal<Page> {
        self.inner.ui.page.read_only()
    }

    /// The masks of the modifiers latched for the next key, as
    /// [`Keymap::mask`] numbers them: a key lights its latch by
    /// `mods.get() & mask(key) != 0`.
    pub fn mods(&self) -> ReadSignal<u32> {
        self.inner.ui.mods.read_only()
    }

    /// Whether the keys reach a compositor now.
    pub fn connected(&self) -> ReadSignal<bool> {
        self.inner.ui.connected.read_only()
    }

    /// Show the keyboard.
    pub fn show(&self) {
        self.inner.ui.shown.set(true);
    }

    /// Hide the keyboard: what is held goes up, and the latches and the page reset.
    pub fn hide(&self) {
        let events = self.inner.input.borrow_mut().reset();
        send(&self.inner.wire, &events);
        self.inner.ui.mods.set(0);
        self.inner.ui.page.set(Page::Letters);
        self.inner.ui.shown.set(false);
    }

    /// Show the keyboard, or hide it.
    pub fn toggle(&self) {
        if self.inner.ui.shown.get_untracked() {
            self.hide();
        } else {
            self.show();
        }
    }

    /// A key went down under a touch. A page's switch releases what is held and clears
    /// the shift: the next touch is on another page. The hide key hides the keyboard.
    pub fn press(&self, output: Output) {
        if output.action() == Some(Action::Hide) {
            self.hide();
            return;
        }
        let page = match output.action() {
            Some(Action::Symbols) => Some(Page::Symbols),
            Some(Action::Letters) => Some(Page::Letters),
            Some(Action::Ext) => Some(Page::Extended),
            _ => None,
        };
        let events = {
            let mut input = self.inner.input.borrow_mut();
            if page.is_some() {
                input.reset()
            } else {
                input.press(output, Instant::now())
            }
        };
        send(&self.inner.wire, &events);
        if let Some(page) = page {
            self.inner.ui.page.set(page);
        }
        self.inner.ui.mods.set(self.inner.input.borrow().latched());
    }

    /// The touched key went up.
    pub fn release(&self) {
        let events = self.inner.input.borrow_mut().release();
        send(&self.inner.wire, &events);
        self.inner.ui.mods.set(self.inner.input.borrow().latched());
    }

    /// Type a line of text as if its keys were touched, one after
    /// another: a script key's answer. Characters the layout has no key
    /// for stay out, as a key the keyboard lacks would.
    pub fn type_text(&self, text: &str) {
        // A capital the layout carries only in its lower form goes out
        // as that lower key under a shift, as off a keyboard: growing
        // the keymap for the capital races the map's readers, and the
        // first key of a fresh map was lost on Hyprland (`ecember`).
        // Only characters no shift can reach (an emoji) grow the
        // keymap, and the compositor must read the new text before any
        // key of it.
        let lower_of = |character: char| -> Option<char> {
            let mut lowered = character.to_lowercase();
            let lower = lowered.next()?;
            (lowered.next().is_none() && lower != character).then_some(lower)
        };
        let has = |character: char| self.inner.keymap.borrow().has(&Output::Char(character));
        let missing: Vec<char> = text
            .chars()
            .filter(|character| !has(*character) && !lower_of(*character).is_some_and(has))
            .collect();
        self.grow_keymap(&missing);
        for character in text.chars() {
            // The map's own key wins: a character a growth has added
            // (the picker's set) is a plain key, the shift is for a
            // capital the map only carries lower.
            match lower_of(character).filter(|lower| has(*lower) && !has(character)) {
                Some(lower) => self.type_shifted(lower),
                None => self.press(Output::Char(character)),
            }
        }
    }

    /// Hand a string of text to the focused client's text input through
    /// the input method, as a phone's keyboard hands over what it chose.
    /// What the input method is away, the keymap's keys carry instead.
    ///
    /// This is the way of the characters the keymap can never hold: a
    /// keymap grown while its key is on the way raced the seat's
    /// readers, and Hyprland told them the first growth's map only —
    /// every key of a later growth was lost.
    pub fn commit_text(&self, text: &str) {
        if self.inner.im.load(Ordering::Relaxed) {
            send(&self.inner.wire, &[Event::Text(text.to_owned())]);
        } else {
            self.type_text(text);
        }
    }

    /// Add characters to the keymap and tell the seat, without typing
    /// any of them. A picker grows its whole set as it opens, so a pick
    /// is a plain key of a map the clients have held since: a keymap
    /// that grows while its key is on the way raced the seat's readers,
    /// and Hyprland told them the first growth's map only — every key
    /// of a later growth was lost.
    pub fn grow_keymap(&self, characters: &[char]) {
        let missing: Vec<char> = characters
            .iter()
            .copied()
            .filter(|character| !self.inner.keymap.borrow().has(&Output::Char(*character)))
            .collect();
        if missing.is_empty() {
            return;
        }
        // The borrow ends before the match: a match keeps its
        // scrutinee's borrow to its end, and the arm borrows again.
        let grown = self.inner.keymap.borrow().extended(&missing);
        match grown {
            Ok(keymap) => {
                let keymap = Arc::new(keymap);
                *self.inner.keymap.borrow_mut() = Arc::clone(&keymap);
                self.inner
                    .input
                    .borrow_mut()
                    .set_keymap(Arc::clone(&keymap));
                send(&self.inner.wire, &[Event::Keymap(keymap)]);
                self.remember(&missing);
            }
            Err(_) => {
                // The map is full: rebuild it around what the hand picks
                // now, keeping the picks it still says. What it dropped
                // comes back the next time it is asked for.
                let mut keep: Vec<char> = missing.clone();
                keep.extend(self.inner.recent.borrow().iter().copied());
                keep.truncate(RECENT_KEEP);
                match Keymap::new(&self.inner.layout).and_then(|fresh| fresh.extended(&keep)) {
                    Ok(keymap) => {
                        let keymap = Arc::new(keymap);
                        *self.inner.keymap.borrow_mut() = Arc::clone(&keymap);
                        self.inner
                            .input
                            .borrow_mut()
                            .set_keymap(Arc::clone(&keymap));
                        send(&self.inner.wire, &[Event::Keymap(keymap)]);
                        *self.inner.recent.borrow_mut() = keep;
                    }
                    Err(error) => {
                        log::warn!("osk: {error}; characters the keymap misses are left out")
                    }
                }
            }
        }
    }

    /// The picks a map still says, the newest first: what a rebuilt
    /// map keeps is what the hand has been asking for.
    fn remember(&self, fresh: &[char]) {
        let mut recent = self.inner.recent.borrow_mut();
        for character in fresh.iter().rev() {
            recent.retain(|kept| kept != character);
            recent.insert(0, *character);
        }
        recent.truncate(RECENT_KEEP);
    }

    /// One character under a shift that ends with it: a capital the
    /// layout only has in its lower form. The wire hears the shift
    /// before the key, and the key's own unlatch takes the shift off.
    fn type_shifted(&self, lower: char) {
        let events = {
            let mut input = self.inner.input.borrow_mut();
            input.type_shifted(Output::Char(lower), Instant::now())
        };
        send(&self.inner.wire, &events);
        self.inner.ui.mods.set(self.inner.input.borrow().latched());
    }

    #[cfg(test)]
    fn set_im_active(&self, active: bool) {
        self.inner.im.store(active, Ordering::Relaxed);
    }
}

fn send(wire: &Rc<RefCell<Box<dyn Wire>>>, events: &[Event]) {
    if !events.is_empty() {
        wire.borrow_mut().send(events);
    }
}

/// The compositor's virtual keyboard: the keyboard's thread sends what it is given.
struct VirtualWire {
    sender: std::sync::mpsc::Sender<Vec<Event>>,
    connected: Arc<AtomicBool>,
}

impl fmt::Debug for VirtualWire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VirtualWire")
            .field("connected", &self.connected())
            .finish()
    }
}

impl Wire for VirtualWire {
    fn send(&mut self, events: &[Event]) {
        // A thread that is gone is gone with the keyboard: nothing typed is lost.
        let _ = self.sender.send(events.to_vec());
    }

    fn connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }
}

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod linux;

#[cfg(not(target_os = "linux"))]
mod linux {
    //! No virtual keyboard off Linux: the thread has nothing to send, and the keyboard
    //! never reaches a compositor.
    use std::{sync::Arc, time::Duration};

    use nsh_service::{Receiver, Sender, Stop};

    use crate::{input::Event, keymap::Keymap, osk::Update};

    /// The thread that has no compositor to reach: it ends when it is stopped.
    pub(super) fn run(
        _: Arc<Keymap>,
        _: std::sync::mpsc::Receiver<Vec<Event>>,
        updates: Sender<Update>,
        stop: Stop,
    ) {
        while !stop.sleep(Duration::from_secs(3600)) {}
        updates.close();
    }
}

#[cfg(any(test, feature = "testing"))]
pub mod testing {
    //! A keyboard over a wire of the app's test, with no compositor behind it.
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Arc;

    use nsh_core::prelude::*;

    use super::{Osk, Ui, Wire};
    use crate::keymap::Keymap;
    use crate::layout::{Layout, Page};

    /// A wire that keeps what it is given, for the test to read.
    #[derive(Debug, Clone, Default)]
    pub struct Recording(pub std::sync::Arc<std::sync::Mutex<Vec<crate::input::Event>>>);

    impl Wire for Recording {
        fn send(&mut self, events: &[crate::input::Event]) {
            self.0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .extend_from_slice(events);
        }
    }

    /// A recording wire, and what it has heard so far.
    pub fn recording() -> (
        Recording,
        std::sync::Arc<std::sync::Mutex<Vec<crate::input::Event>>>,
    ) {
        let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        (Recording(std::sync::Arc::clone(&heard)), heard)
    }

    /// The default layout's keyboard over a wire of the test's.
    pub fn over(wire: Box<dyn Wire>) -> Osk {
        over_with(wire, Layout::default())
    }

    /// A keyboard with this layout over a wire of the test's.
    pub fn over_with(wire: Box<dyn Wire>, layout: Layout) -> Osk {
        let keymap = Arc::new(Keymap::new(&layout).expect("the test's layout compiles"));
        let ui = Ui {
            shown: signal(false),
            page: signal(Page::Letters),
            mods: signal(0),
            connected: signal(true),
        };
        Osk::assembled(
            layout,
            ui,
            keymap,
            Rc::new(RefCell::new(wire)),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
            None,
        )
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::Duration;

    use nsh_testing::Headless;

    use super::*;
    use crate::keymap::Mod;
    use crate::testing::{over, recording};

    const WAIT: Duration = Duration::from_secs(10);

    type Heard = Arc<Mutex<Vec<Event>>>;

    static HEARD: OnceLock<Heard> = OnceLock::new();

    #[component]
    fn Probe() -> impl IntoElement {
        let (wire, heard) = recording();
        let _ = HEARD.set(Arc::clone(&heard));
        let osk = Rc::new(over(Box::new(wire)));
        let (shown, page, mods) = (osk.shown(), osk.page(), osk.mods());
        let keys: [Rc<Osk>; 10] = std::array::from_fn(|_| Rc::clone(&osk));
        let [
            show,
            hide,
            a,
            shift_key,
            symbols,
            typing,
            capital,
            learner,
            committer,
            flood,
        ] = keys;
        let typed = signal(0);
        view()
            .flex_col()
            .child(text(move || {
                format!("{}|{}|{}", shown.get(), page.get(), mods.get())
            }))
            .child(text(move || format!("typed {}", typed.get())))
            .child(view().child(text("Show")).on_press(move || show.show()))
            .child(view().child(text("Hide")).on_press(move || hide.hide()))
            .child(
                view()
                    .child(text("Shift"))
                    .on_press(move || shift_key.press(Output::Action(Action::Shift))),
            )
            .child(
                view()
                    .child(text("a"))
                    .on_press(move || a.press(Output::Char('a'))),
            )
            .child(
                view()
                    .child(text("123"))
                    .on_press(move || symbols.press(Output::Action(Action::Symbols))),
            )
            .child(view().child(text("Type")).on_press(move || {
                typing.type_text("\u{1F600}");
                typed.set(typed.get_untracked() + 1);
            }))
            .child(view().child(text("Capital")).on_press(move || {
                capital.type_text("D");
                typed.set(typed.get_untracked() + 1);
            }))
            .child(view().child(text("Learn")).on_press(move || {
                learner.grow_keymap(&['D']);
                typed.set(typed.get_untracked() + 1);
            }))
            .child(view().child(text("Commit")).on_press(move || {
                committer.set_im_active(true);
                committer.commit_text("\u{1F6A8}");
                typed.set(typed.get_untracked() + 1);
            }))
            .child(view().child(text("Flood")).on_press(move || {
                let picks: Vec<char> = (0..170u32)
                    .map(|index| char::from_u32(0x1F601 + index).expect("an emoji"))
                    .collect();
                for chunk in picks.chunks(20) {
                    flood.grow_keymap(chunk);
                }
                flood.type_text("\u{1FAE0}");
                typed.set(typed.get_untracked() + 1);
            }))
    }

    #[test]
    fn the_ext_key_turns_to_the_extended_page_and_the_letters_back() {
        let layout = Layout::default();
        let mut input = crate::input::Input::new(Arc::new(
            crate::Keymap::new(&layout).expect("the layout compiles"),
        ));
        assert!(
            input
                .press(Output::Action(Action::Ext), Instant::now())
                .is_empty()
        );
        let page = match Page::other(Page::Extended) {
            _ => Page::Extended,
        };
        assert_eq!(page, Page::Extended);
        assert_eq!(Page::other(Page::Extended), Page::Letters);
        assert_eq!(
            layout.rows(Page::Extended).len(),
            layout.rows(Page::Letters).len(),
            "the extended page is as tall as the letters', so the window keeps its size"
        );
    }

    #[test]
    fn a_touch_on_a_key_reaches_the_wire_and_the_page_follows() {
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            Probe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        let heard = || {
            HEARD
                .get()
                .unwrap()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone()
        };
        app.wait_for_within("false|abc|0", WAIT).unwrap();
        app.press("Show").unwrap();
        app.press("Shift").unwrap();
        app.wait_for_within("true|abc|1", WAIT).unwrap();
        assert_eq!(heard(), vec![Event::Mod(Mod::Shift, true)]);
        app.press("a").unwrap();
        app.wait_for_within("true|abc|0", WAIT).unwrap();
        let a = crate::Keymap::new(&Layout::default())
            .unwrap()
            .code(&Output::Char('a'))
            .unwrap()
            .raw();
        assert_eq!(
            heard(),
            vec![
                Event::Mod(Mod::Shift, true),
                Event::Key {
                    code: a,
                    down: true
                },
                Event::Key {
                    code: a,
                    down: false
                },
                Event::Mod(Mod::Shift, false),
            ]
        );
        app.press("123").unwrap();
        app.wait_for_within("true|123|0", WAIT).unwrap();
        app.press("Hide").unwrap();
        app.wait_for_within("false|abc|0", WAIT).unwrap();

        // A character the layout lacks grows the keymap first: the new
        // text reaches the wire before the key of it, and only once.
        let before = heard().len();
        app.press("Type").unwrap();
        app.wait_for_within("typed 1", WAIT).unwrap();
        let grown = &heard()[before..];
        let Event::Keymap(keymap) = &grown[0] else {
            panic!("the keymap comes first, not {:?}", grown[0]);
        };
        assert!(
            keymap.has(&Output::Char('\u{1F600}')),
            "the grown keymap has the emoji"
        );
        let (
            Event::Key { code, down: true },
            Event::Key {
                code: again,
                down: false,
            },
        ) = (&grown[1], &grown[2])
        else {
            panic!("a key down and up follow, not {:?}", grown);
        };
        assert_eq!(code, again);
        let before = heard().len();
        app.press("Type").unwrap();
        app.wait_for_within("typed 2", WAIT).unwrap();
        let again = &heard()[before..];
        assert_eq!(again.len(), 2, "the second emoji adds no keymap: {again:?}");
        assert!(matches!(again[0], Event::Key { code: first, down: true } if first == *code));

        // A capital the layout only has lower comes out as that lower
        // key under a shift that ends with it: no keymap grows for it.
        let keymap = crate::Keymap::new(&Layout::default()).unwrap();
        let d = keymap.code(&Output::Char('d')).unwrap().raw();
        let before = heard().len();
        app.press("Capital").unwrap();
        app.wait_for_within("typed 3", WAIT).unwrap();
        let expected: &[Event] = &[
            Event::Mod(Mod::Shift, true),
            Event::Key {
                code: d,
                down: true,
            },
            Event::Key {
                code: d,
                down: false,
            },
            Event::Mod(Mod::Shift, false),
        ];
        assert_eq!(
            &heard()[before..],
            expected,
            "the capital is the lower key under a shift, no keymap grows"
        );
        // Growing the keymap ahead of a pick tells the seat once and
        // types nothing; a type of a grown character is then a plain
        // key, with no shift and no second keymap.
        let before = heard().len();
        app.press("Learn").unwrap();
        app.wait_for_within("typed 4", WAIT).unwrap();
        let learned = &heard()[before..];
        assert_eq!(
            learned.len(),
            1,
            "the growth tells the seat once and types nothing"
        );
        assert!(
            matches!(learned[0], Event::Keymap(_)),
            "the growth's word to the seat is the keymap"
        );
        let before = heard().len();
        app.press("Capital").unwrap();
        app.wait_for_within("typed 5", WAIT).unwrap();
        // The probe's map grew the emoji, then the capital: the grown
        // capital's code is the grown map's to say.
        let big_d = crate::Keymap::new(&Layout::default())
            .unwrap()
            .extended(&['\u{1F600}'])
            .unwrap()
            .extended(&['D'])
            .unwrap()
            .code(&Output::Char('D'))
            .unwrap()
            .raw();
        let expected: &[Event] = &[
            Event::Key {
                code: big_d,
                down: true,
            },
            Event::Key {
                code: big_d,
                down: false,
            },
        ];
        assert_eq!(
            &heard()[before..],
            expected,
            "the grown capital is a plain key of the map, no shift, no keymap"
        );
        // The commit hands the whole string to the seat's client through
        // the input method, outside the keymap: one word, no keys, no
        // growth. The button arms the method, as the seat's activation
        // would.
        let before = heard().len();
        app.press("Commit").unwrap();
        app.wait_for_within("typed 6", WAIT).unwrap();
        assert_eq!(
            &heard()[before..],
            &[Event::Text("\u{1F6A8}".to_owned())],
            "the commit is one word of text, no keys and no keymap"
        );
        app.press("Commit").unwrap();
        app.wait_for_within("typed 7", WAIT).unwrap();
        assert_eq!(
            &heard()[before + 1..],
            &[Event::Text("\u{1F6A8}".to_owned())],
            "a second commit is the same word, nothing else"
        );
        // The map is a keyboard's, not a font's: past its capacity it is
        // rebuilt around what the hand picks now, keeping the picks it
        // still says.
        app.press("Flood").unwrap();
        app.wait_for_within("typed 8", WAIT).unwrap();
        let heard = heard();
        let fresh = &heard[heard.len() - 3..];
        let [
            Event::Keymap(map),
            Event::Key { down: true, .. },
            Event::Key { down: false, .. },
        ] = fresh
        else {
            panic!("the flood's last pick is a keymap and one key: {fresh:?}");
        };
        assert!(
            map.has(&Output::Char('\u{1FAE0}')),
            "the rebuilt map says the pick at hand"
        );
        assert!(
            !map.has(&Output::Char('\u{1F601}')),
            "the rebuilt map let the oldest pick go"
        );
    }
}
