//! The keys of the keyboard: what each one shows and what it types.
//!
//! A layout is two pages of rows of keys. Every key is so many keys wide (`units`, one for a
//! letter), and the rows of a page fill the same width. The keyboard draws them; [`Output`]
//! is what a press becomes.

use std::fmt;

/// A key that does something else than a character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    /// Latch the shift for the next key: `a` types `A`.
    Shift,
    /// Delete the character before the caret; repeats while the key is held.
    Backspace,
    /// A new line.
    Enter,
    /// Show the page with the digits and the symbols.
    Symbols,
    /// Show the page with the letters.
    Letters,
    /// Hide the keyboard: nothing types, the keyboard goes.
    Hide,
}

impl Action {
    /// The key's label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Shift => "shift",
            Self::Backspace => "backspace",
            Self::Enter => "enter",
            Self::Symbols => "123",
            Self::Letters => "abc",
            Self::Hide => "hide",
        }
    }
}

/// What a key types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Output {
    /// A spacer: the gap that centers a shorter row. Nothing types.
    None,
    /// A character: the key types it as its keysym. A letter's key also has its uppercase.
    Char(char),
    /// The action.
    Action(Action),
}

impl Output {
    /// The character, when the key types one.
    pub fn character(self) -> Option<char> {
        match self {
            Self::Char(character) => Some(character),
            _ => None,
        }
    }

    /// The action, when the key is one.
    pub fn action(self) -> Option<Action> {
        match self {
            Self::Action(action) => Some(action),
            _ => None,
        }
    }
}

/// The look of a key: the keyboard picks its color and weight by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A character, an arrow: a plain key.
    Key,
    /// Shift, backspace, enter, a page's switch, the hide key: a key that stands out.
    Action,
}

/// One key of the keyboard.
#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    /// What the key shows (a letter, a symbol, or an action's word).
    pub label: String,
    /// What a press types.
    pub output: Output,
    /// The key's width in keys: one for a letter, one and a half for shift.
    pub units: f32,
    /// The look of the key.
    pub kind: Kind,
}

impl Key {
    /// A key one key wide.
    pub fn new(label: impl Into<String>, output: Output, kind: Kind) -> Self {
        Self {
            label: label.into(),
            output,
            units: 1.0,
            kind,
        }
    }

    /// The key, this many keys wide.
    pub fn wide(mut self, units: f32) -> Self {
        self.units = units;
        self
    }

    /// A character key.
    pub fn character(character: char) -> Self {
        Self::new(character.to_string(), Output::Char(character), Kind::Key)
    }

    /// A spacer of half a key: nothing shows, nothing types.
    pub fn half_space() -> Self {
        Self::new(String::new(), Output::None, Kind::Key).wide(0.5)
    }
}

/// A row of keys.
pub type Row = Vec<Key>;

/// A page of the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Page {
    /// The letters.
    #[default]
    Letters,
    /// The digits and the symbols.
    Symbols,
}

impl Page {
    /// The other page.
    pub fn other(self) -> Self {
        match self {
            Self::Letters => Self::Symbols,
            Self::Symbols => Self::Letters,
        }
    }

    /// What the key that switches to this page shows.
    pub fn label(self) -> &'static str {
        match self {
            Self::Letters => Action::Letters.label(),
            Self::Symbols => Action::Symbols.label(),
        }
    }
}

impl fmt::Display for Page {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// The keys of the keyboard, page by page.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// The page with the letters.
    pub letters: Vec<Row>,
    /// The page with the digits and the symbols.
    pub symbols: Vec<Row>,
}

impl Default for Layout {
    fn default() -> Self {
        Self::qwerty()
    }
}

impl Layout {
    /// The usual layout: four rows of QWERTY letters, with the digits and the common symbols
    /// on the other page. The bottom row has the page's switch, a comma, the space bar (four
    /// keys), a period, enter and the key that hides the keyboard; the action keys of the
    /// other rows are one and a half keys wide.
    pub fn qwerty() -> Self {
        let letters = |row: &str| row.chars().map(Key::character).collect::<Row>();
        let action = |label: &str, units: f32| {
            Key::new(label, Output::Action(action_of(label)), Kind::Action).wide(units)
        };
        let bottom = |page: Page| {
            vec![
                action(Page::other(page).label(), 1.5),
                Key::character(','),
                Key::character(' ').wide(4.0),
                Key::character('.'),
                action(Action::Enter.label(), 1.5),
                action(Action::Hide.label(), 1.0),
            ]
        };
        Self {
            letters: vec![
                letters("qwertyuiop"),
                [
                    vec![Key::half_space()],
                    letters("asdfghjkl"),
                    vec![Key::half_space()],
                ]
                .concat(),
                [
                    vec![action("shift", 1.5)],
                    letters("zxcvbnm"),
                    vec![action("backspace", 1.5)],
                ]
                .concat(),
                bottom(Page::Letters),
            ],
            symbols: vec![
                letters("1234567890"),
                letters("@#$_&-+()/"),
                letters("=\\<*\"':;!?"),
                bottom(Page::Symbols),
            ],
        }
    }

    /// The rows of a page.
    pub fn rows(&self, page: Page) -> &[Row] {
        match page {
            Page::Letters => &self.letters,
            Page::Symbols => &self.symbols,
        }
    }

    /// Everything the layout types, each once, in the order of its keys.
    pub fn outputs(&self) -> Vec<Output> {
        let mut outputs = Vec::new();
        for page in [Page::Letters, Page::Symbols] {
            for key in self.rows(page).iter().flatten() {
                if key.output != Output::None && !outputs.contains(&key.output) {
                    outputs.push(key.output);
                }
            }
        }
        outputs
    }
}

fn action_of(label: &str) -> Action {
    match label {
        "shift" => Action::Shift,
        "backspace" => Action::Backspace,
        "enter" => Action::Enter,
        "123" => Action::Symbols,
        "abc" => Action::Letters,
        "hide" => Action::Hide,
        _ => unreachable!("the layout's own action labels"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widths(layout: &Layout, page: Page) -> Vec<f32> {
        layout
            .rows(page)
            .iter()
            .map(|row| row.iter().map(|key| key.units).sum())
            .collect()
    }

    #[test]
    fn every_row_of_the_default_layout_is_ten_keys_wide() {
        for page in [Page::Letters, Page::Symbols] {
            let widths = widths(&Layout::default(), page);
            assert_eq!(widths, vec![10.0; widths.len()], "{page}");
        }
    }

    #[test]
    fn the_outputs_are_the_keys_that_type_each_once() {
        let layout = Layout::default();
        let outputs = layout.outputs();
        assert!(outputs.contains(&Output::Char('q')));
        assert!(outputs.contains(&Output::Char(' ')));
        assert!(outputs.contains(&Output::Action(Action::Shift)));
        assert!(outputs.contains(&Output::Action(Action::Hide)));
        assert!(!outputs.contains(&Output::None));
        let comma = outputs
            .iter()
            .filter(|output| **output == Output::Char(','))
            .count();
        assert_eq!(comma, 1, "the comma is on both pages, it types once");
        assert_eq!(
            outputs
                .iter()
                .filter(|output| output.action() == Some(Action::Enter))
                .count(),
            1
        );
    }

    #[test]
    fn a_page_switches_to_the_other_and_names_its_key() {
        assert_eq!(Page::Letters.other(), Page::Symbols);
        assert_eq!(Page::Symbols.label(), "123");
        assert_eq!(Page::Letters.label(), "abc");
        assert_eq!(Page::Letters.to_string(), "abc");
    }
}
