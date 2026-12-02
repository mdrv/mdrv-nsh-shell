//! What a touch on a key becomes, in order.
//!
//! [`Input`] is the keyboard's hand: it knows the shift latch and the key that is held,
//! and turns a press, a release or the passing of time into the [`Event`]s a keyboard
//! device sends, in the order the compositor expects them.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::keymap::Keymap;
use crate::layout::{Action, Output};

/// One step of the keyboard, as its device sends it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// Press (`down`) or release a keycode of the keymap.
    Key {
        /// The keycode, as the keymap numbers it.
        code: u32,
        /// Whether the key goes down; otherwise it goes up.
        down: bool,
    },
    /// The shift modifier goes on or off. It comes before the key it applies to.
    Shift(bool),
}

/// How long a key is held before it repeats.
pub const REPEAT_DELAY: Duration = Duration::from_millis(450);

/// How often a held key repeats.
pub const REPEAT_EVERY: Duration = Duration::from_millis(60);

/// The keyboard's hand: the shift latch and the held key.
#[derive(Debug)]
pub struct Input {
    keymap: Arc<Keymap>,
    shift: bool,
    held: Option<Output>,
    held_since: Instant,
    repeated_at: Option<Instant>,
}

impl Input {
    /// A hand over a keymap, with nothing latched and nothing held.
    pub fn new(keymap: Arc<Keymap>) -> Self {
        Self {
            keymap,
            shift: false,
            held: None,
            held_since: Instant::now(),
            repeated_at: None,
        }
    }

    /// Whether the shift is latched for the next key.
    pub fn shift(&self) -> bool {
        self.shift
    }

    /// The key that is held, when one is.
    pub fn held(&self) -> Option<Output> {
        self.held
    }

    /// A key went down. A letter or a symbol types at once (down, up); the backspace
    /// stays down until [`release`](Self::release); shift latches itself for the next
    /// key, which lets go of it. The page switches and the hide key are the keyboard's
    /// to draw, not the compositor's to hear: they type nothing.
    pub fn press(&mut self, output: Output, now: Instant) -> Vec<Event> {
        if self.held.is_some() {
            return Vec::new();
        }
        let mut events = Vec::new();
        match output {
            Output::None => {}
            Output::Action(Action::Shift) => {
                self.shift = !self.shift;
                events.push(Event::Shift(self.shift));
            }
            Output::Action(Action::Symbols | Action::Letters | Action::Hide) => {}
            Output::Action(Action::Backspace) => {
                self.down(output, &mut events);
                self.held = Some(output);
                self.held_since = now;
                self.repeated_at = None;
            }
            _ => {
                self.down(output, &mut events);
                self.up(output, &mut events);
                self.unlatch(&mut events);
            }
        }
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

    /// The keyboard hid: what is held goes up and the latch clears.
    pub fn reset(&mut self) -> Vec<Event> {
        let mut events = self.release();
        if self.shift {
            self.shift = false;
            events.push(Event::Shift(false));
        }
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

    fn unlatch(&mut self, events: &mut Vec<Event>) {
        if self.shift {
            self.shift = false;
            events.push(Event::Shift(false));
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
        assert!(input.shift());
        let typed = input.press(Output::Char('q'), Instant::now());
        assert_eq!(
            typed.last(),
            Some(&Event::Shift(false)),
            "the key lets the shift go"
        );
        assert_eq!(
            &typed[..2],
            &q[..],
            "the keycode is the same: the keymap has the upper case"
        );
        assert!(!input.shift());
    }

    #[test]
    fn shift_toggles_and_the_page_switches_type_nothing() {
        let mut input = input();
        let events = input.press(Output::Action(Action::Shift), Instant::now());
        assert_eq!(events, vec![Event::Shift(true)]);
        let events = input.press(Output::Action(Action::Shift), Instant::now());
        assert_eq!(events, vec![Event::Shift(false)]);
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
        assert_eq!(events.last(), Some(&Event::Shift(false)));
        assert!(!input.shift());
        assert_eq!(input.held(), None);
    }

    impl Event {
        fn code(&self) -> Option<u32> {
            match self {
                Self::Key { code, .. } => Some(*code),
                Self::Shift(_) => None,
            }
        }
    }
}
