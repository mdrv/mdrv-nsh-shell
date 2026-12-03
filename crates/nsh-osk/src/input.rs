//! What a touch on a key becomes, in order.
//!
//! [`Input`] is the keyboard's hand: it knows the shift latch and the key that is held,
//! and turns a press, a release or the passing of time into the [`Event`]s a keyboard
//! device sends, in the order the compositor expects them.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::keymap::{Keymap, Mod};
use crate::layout::{Action, Output};

/// One step of the keyboard, as its device sends it.
#[derive(Debug, Clone)]
pub enum Event {
    /// Press (`down`) or release a keycode of the keymap.
    Key {
        /// The keycode, as the keymap numbers it.
        code: u32,
        /// Whether the key goes down; otherwise it goes up.
        down: bool,
    },
    /// A modifier goes on or off. It comes before the key it applies to.
    Mod(Mod, bool),
    /// The keymap has grown (an app typed characters no layout carries):
    /// the map to read every later key with. The device tells the
    /// compositor the new text before any key of it.
    Keymap(std::sync::Arc<crate::keymap::Keymap>),
    /// A string handed over whole, outside the keymap: the input
    /// method's word to a client's text input.
    Text(String),
}

/// Key events hold their keys by value; a grown keymap is the one identity.
impl PartialEq for Event {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Key { code: a, down: x }, Self::Key { code: b, down: y }) => a == b && x == y,
            (Self::Mod(a, x), Self::Mod(b, y)) => a == b && x == y,
            (Self::Keymap(a), Self::Keymap(b)) => std::sync::Arc::ptr_eq(a, b),
            (Self::Text(a), Self::Text(b)) => a == b,
            _ => false,
        }
    }
}

/// How long a key is held before it repeats.
pub const REPEAT_DELAY: Duration = Duration::from_millis(450);

/// How often a held key repeats.
pub const REPEAT_EVERY: Duration = Duration::from_millis(60);

/// The keyboard's hand: the latched modifiers and the held key.
#[derive(Debug)]
pub struct Input {
    keymap: Arc<Keymap>,
    latched: u32,
    held: Option<Output>,
    held_since: Instant,
    repeated_at: Option<Instant>,
}

impl Input {
    /// A hand over a keymap, with nothing latched and nothing held.
    pub fn new(keymap: Arc<Keymap>) -> Self {
        Self {
            keymap,
            latched: 0,
            held: None,
            held_since: Instant::now(),
            repeated_at: None,
        }
    }

    /// A grown keymap, once an app has typed beyond the layout.
    pub fn set_keymap(&mut self, keymap: Arc<Keymap>) {
        self.keymap = keymap;
    }

    /// The masks of the modifiers latched for the next key.
    pub fn latched(&self) -> u32 {
        self.latched
    }

    /// Whether a modifier is latched for the next key.
    pub fn latched_mod(&self, m: Mod) -> bool {
        self.latched & self.keymap.mask(m) != 0
    }

    /// The key that is held, when one is.
    pub fn held(&self) -> Option<Output> {
        self.held
    }

    /// A key went down. A letter, a symbol or a cursor key types at once (down, up);
    /// the backspace stays down until [`release`](Self::release); a modifier latches
    /// itself for the next key, which lets go of it. The page switches, the extended
    /// row's toggle, the date and the hide key are the keyboard's to draw, not the
    /// compositor's to hear: they type nothing.
    pub fn press(&mut self, output: Output, now: Instant) -> Vec<Event> {
        if self.held.is_some() {
            return Vec::new();
        }
        let mut events = Vec::new();
        match output {
            Output::None => {}
            Output::Action(action) => match action {
                Action::Shift => self.toggle(Mod::Shift, &mut events),
                Action::Ctrl => self.toggle(Mod::Control, &mut events),
                Action::Super => self.toggle(Mod::Super, &mut events),
                Action::Alt => self.toggle(Mod::Alt, &mut events),
                Action::Symbols | Action::Letters | Action::Ext | Action::Date | Action::Hide => {}
                Action::Backspace => {
                    self.down(output, &mut events);
                    self.held = Some(output);
                    self.held_since = now;
                    self.repeated_at = None;
                }
                Action::Enter => {
                    self.down(output, &mut events);
                    self.up(output, &mut events);
                    self.unlatch(&mut events);
                }
            },
            _ => {
                self.down(output, &mut events);
                self.up(output, &mut events);
                self.unlatch(&mut events);
            }
        }
        events
    }

    /// Types a key under a shift that ends with it: a capital the
    /// layout only has in its lower form goes out this way, as off a
    /// keyboard. Growing the keymap for the capital instead races the
    /// map's readers, and Hyprland dropped a key of a fresh map.
    pub fn type_shifted(&mut self, output: Output, now: Instant) -> Vec<Event> {
        if self.held.is_some() {
            return Vec::new();
        }
        self.latched |= self.keymap.mask(Mod::Shift);
        let mut events = vec![Event::Mod(Mod::Shift, true)];
        events.extend(self.press(output, now));
        events
    }

    /// The held key went up.
    pub fn release(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        if let Some(output) = self.held.take() {
            self.up(output, &mut events);
            self.unlatch(&mut events);
        }
        events
    }

    /// Time passed: a key held long enough repeats.
    pub fn tick(&mut self, now: Instant) -> Vec<Event> {
        let Some(output) = self.held else {
            return Vec::new();
        };
        let since = now.saturating_duration_since(self.held_since);
        if since < REPEAT_DELAY {
            return Vec::new();
        }
        let due = self
            .repeated_at
            .is_none_or(|at| now.saturating_duration_since(at) >= REPEAT_EVERY);
        if !due {
            return Vec::new();
        }
        let mut events = Vec::new();
        self.up(output, &mut events);
        self.down(output, &mut events);
        self.repeated_at = Some(now);
        events
    }

    /// The keyboard hid: what is held goes up and the latches clear.
    pub fn reset(&mut self) -> Vec<Event> {
        let mut events = self.release();
        self.unlatch(&mut events);
        events
    }

    fn down(&self, output: Output, events: &mut Vec<Event>) {
        if let Some(code) = self.keymap.code(&output) {
            events.push(Event::Key {
                code: code.raw(),
                down: true,
            });
        }
    }

    fn up(&self, output: Output, events: &mut Vec<Event>) {
        if let Some(code) = self.keymap.code(&output) {
            events.push(Event::Key {
                code: code.raw(),
                down: false,
            });
        }
    }

    fn toggle(&mut self, m: Mod, events: &mut Vec<Event>) {
        let mask = self.keymap.mask(m);
        let on = self.latched & mask == 0;
        self.latched = if on {
            self.latched | mask
        } else {
            self.latched & !mask
        };
        events.push(Event::Mod(m, on));
    }

    fn unlatch(&mut self, events: &mut Vec<Event>) {
        for m in Mod::ALL {
            if self.latched_mod(m) {
                self.latched &= !self.keymap.mask(m);
                events.push(Event::Mod(m, false));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> Input {
        Input::new(Arc::new(
            Keymap::new(&crate::layout::Layout::qwerty()).unwrap(),
        ))
    }

    #[test]
    fn a_letter_types_and_lets_the_next_one_be_small_again() {
        let mut input = input();
        let q = input.press(Output::Char('q'), Instant::now());
        assert_eq!(
            q,
            vec![
                Event::Key {
                    code: 8,
                    down: true
                },
                Event::Key {
                    code: 8,
                    down: false
                }
            ]
        );
        input.press(Output::Action(Action::Shift), Instant::now());
        assert!(input.latched_mod(Mod::Shift));
        let typed = input.press(Output::Char('q'), Instant::now());
        assert_eq!(
            typed.last(),
            Some(&Event::Mod(Mod::Shift, false)),
            "the key lets the shift go"
        );
        assert_eq!(
            &typed[..2],
            &q[..],
            "the keycode is the same: the keymap has the upper case"
        );
        assert!(!input.latched_mod(Mod::Shift));
    }

    #[test]
    fn shift_toggles_and_the_page_switches_type_nothing() {
        let mut input = input();
        let events = input.press(Output::Action(Action::Shift), Instant::now());
        assert_eq!(events, vec![Event::Mod(Mod::Shift, true)]);
        let events = input.press(Output::Action(Action::Shift), Instant::now());
        assert_eq!(events, vec![Event::Mod(Mod::Shift, false)]);
        assert!(
            input
                .press(Output::Action(Action::Symbols), Instant::now())
                .is_empty()
        );
        assert!(
            input
                .press(Output::Action(Action::Hide), Instant::now())
                .is_empty()
        );
        assert!(input.press(Output::None, Instant::now()).is_empty());
    }

    #[test]
    fn a_modifier_latches_the_next_key_and_the_others_follow_the_shift() {
        let mut input = input();
        let events = input.press(Output::Action(Action::Ctrl), Instant::now());
        assert_eq!(events, vec![Event::Mod(Mod::Control, true)]);
        assert!(input.latched_mod(Mod::Control));
        let typed = input.press(Output::Key("Escape"), Instant::now());
        assert_eq!(
            typed.last(),
            Some(&Event::Mod(Mod::Control, false)),
            "the key lets the control go"
        );
        assert!(!input.latched_mod(Mod::Control));
        // Two latches hold together and clear together.
        input.press(Output::Action(Action::Ctrl), Instant::now());
        input.press(Output::Action(Action::Alt), Instant::now());
        let typed = input.press(Output::Char('a'), Instant::now());
        assert_eq!(
            typed
                .iter()
                .filter(|event| matches!(event, Event::Mod(_, false)))
                .count(),
            2,
            "both latches let go"
        );
        assert_eq!(input.latched(), 0);
    }

    #[test]
    fn a_backspace_stays_down_repeats_and_goes_up_once() {
        let mut input = input();
        let start = Instant::now();
        let events = input.press(Output::Action(Action::Backspace), start);
        assert_eq!(events.len(), 1, "the key goes down and stays down");
        assert!(matches!(events[0], Event::Key { down: true, .. }));
        assert_eq!(input.held(), Some(Output::Action(Action::Backspace)));
        assert!(
            input
                .tick(start + REPEAT_DELAY - Duration::from_millis(1))
                .is_empty()
        );
        assert!(
            input.press(Output::Char('a'), start).is_empty(),
            "a second key is ignored while one is held"
        );
        let repeated = input.tick(start + REPEAT_DELAY);
        assert_eq!(repeated.len(), 2, "up, then down again");
        assert!(
            input
                .tick(start + REPEAT_DELAY + REPEAT_EVERY - Duration::from_millis(1))
                .is_empty()
        );
        assert_eq!(input.tick(start + REPEAT_DELAY + REPEAT_EVERY).len(), 2);
        let released = input.release();
        assert_eq!(
            released,
            vec![Event::Key {
                code: events[0].code().unwrap(),
                down: false
            }]
        );
        assert_eq!(input.held(), None);
        assert!(input.release().is_empty(), "nothing is held any more");
        assert!(input.tick(start + REPEAT_DELAY * 2).is_empty());
    }

    #[test]
    fn a_reset_releases_what_is_held_and_clears_the_shift() {
        let mut input = input();
        input.press(Output::Action(Action::Shift), Instant::now());
        let down = input.press(Output::Action(Action::Enter), Instant::now());
        assert_eq!(
            down.len(),
            3,
            "enter goes down and up, and lets the shift go"
        );
        input.press(Output::Action(Action::Shift), Instant::now());
        input.press(Output::Action(Action::Backspace), Instant::now());
        let events = input.reset();
        assert_eq!(
            events.len(),
            2,
            "the backspace goes up and the shift clears"
        );
        assert_eq!(events.last(), Some(&Event::Mod(Mod::Shift, false)));
        assert!(!input.latched_mod(Mod::Shift));
        assert_eq!(input.held(), None);
    }

    impl Event {
        fn code(&self) -> Option<u32> {
            match self {
                Self::Key { code, .. } => Some(*code),
                Self::Mod(..) | Self::Keymap(_) | Self::Text(_) => None,
            }
        }
    }
}
