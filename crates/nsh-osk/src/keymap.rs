//! The keymap the compositor reads, with a keycode per key of the layout.
//!
//! The keyboard sends keycodes, never keysyms: the compositor turns a keycode into a
//! character with the keymap the keyboard hands over. So the layout gets a keymap of its
//! own, with one keycode per thing it types. A letter's key knows both its cases, so the
//! shift modifier works as on a hardware keyboard; a symbol's key knows the one character
//! it shows, which is why a shifted symbol (`?`) is a key of its own on the symbols page.
//!
//! The keymap is compiled here and handed over expanded: the compositor needs nothing but
//! the string.

use std::collections::HashMap;

use xkbcommon::xkb::{self, Keycode};

use crate::error::Error;
use crate::layout::{Action, Layout, Output};

/// A modifier the keyboard can latch for the next key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mod {
    /// The shift.
    Shift,
    /// Control.
    Control,
    /// The super key (the one with a window on it).
    Super,
    /// Alt.
    Alt,
}

impl Mod {
    /// The modifier's name in xkb's keymap, where its mask is read.
    fn name(self) -> &'static str {
        match self {
            Self::Shift => "Shift",
            Self::Control => "Control",
            Self::Super => "Mod4",
            Self::Alt => "Mod1",
        }
    }

    /// The key that carries the modifier in the keymap the keyboard
    /// compiles, under the layout's keys.
    fn key(self) -> &'static str {
        match self {
            Self::Shift => "LFSH",
            Self::Control => "LCTL",
            Self::Super => "LWIN",
            Self::Alt => "LALT",
        }
    }

    /// The keysym of that key.
    fn keysym(self) -> &'static str {
        match self {
            Self::Shift => "Shift_L",
            Self::Control => "Control_L",
            Self::Super => "Super_L",
            Self::Alt => "Alt_L",
        }
    }

    /// Every modifier, in mask order.
    pub const ALL: [Mod; 4] = [Mod::Shift, Mod::Control, Mod::Super, Mod::Alt];
}

/// The keymap of a layout: the text the compositor reads, and the keycode of every key.
#[derive(Debug, Clone)]
pub struct Keymap {
    text: String,
    /// Every key the map numbers, in the order it numbered them.
    outputs: Vec<Output>,
    codes: HashMap<Output, Keycode>,
    masks: HashMap<Mod, u32>,
}

impl Keymap {
    /// The keymap of a layout, compiled and expanded.
    pub fn new(layout: &Layout) -> Result<Self, Error> {
        let outputs = layout.outputs();
        let codes: HashMap<Output, Keycode> = outputs
            .iter()
            .enumerate()
            .filter(|(_, output)| keysyms(output).is_some())
            .map(|(index, output)| (*output, Keycode::new(FIRST_KEYCODE + index as u32)))
            .collect();
        Self::assemble(outputs, codes)
    }

    /// This keymap with more characters numbered: what an emoji picker
    /// types, whose characters no layout carries. Characters the map
    /// already has keep the key they have; the rest take the next keys
    /// over, and the text the compositor reads is compiled again.
    pub fn extended(&self, characters: &[char]) -> Result<Self, Error> {
        let mut outputs = self.outputs.clone();
        for character in characters {
            let output = Output::Char(*character);
            if !self.has(&output) && !outputs.contains(&output) {
                outputs.push(output);
            }
        }
        let mut codes = self.codes.clone();
        for (index, output) in outputs.iter().enumerate() {
            // The numbering counts every key, as a layout's does; only the
            // keys that type take a slot, as a layout's keys do.
            if keysyms(output).is_none() {
                continue;
            }
            codes
                .entry(*output)
                .or_insert_with(|| Keycode::new(FIRST_KEYCODE + index as u32));
        }
        Self::assemble(outputs, codes)
    }

    /// Whether the map numbers this key at all.
    pub fn has(&self, output: &Output) -> bool {
        self.codes.contains_key(output)
    }

    /// Compiles the text over numbered keys and finds the modifiers' masks.
    fn assemble(outputs: Vec<Output>, codes: HashMap<Output, Keycode>) -> Result<Self, Error> {
        let codes: HashMap<Output, Keycode> = codes
            .into_iter()
            .filter(|(_, code)| u32::from(*code) < LAST_KEYCODE)
            .collect();
        if codes.len() as u32 > LAST_KEYCODE - FIRST_KEYCODE {
            return Err(Error::Keymap(
                "the layout has more keys than a keymap holds".to_owned(),
            ));
        }
        let source = source(&outputs, &codes);
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let compiled = xkb::Keymap::new_from_string(
            &context,
            source,
            xkb::KEYMAP_FORMAT_TEXT_V1,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
        .ok_or_else(|| Error::Keymap("xkbcommon refused the keyboard's keymap".to_owned()))?;
        let text = compiled.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1);
        let mut masks = HashMap::new();
        for m in Mod::ALL {
            let index = compiled.mod_get_index(m.name());
            if index == u32::MAX {
                return Err(Error::Keymap(format!(
                    "the keymap has no {} modifier",
                    m.name()
                )));
            }
            masks.insert(m, 1 << index);
        }
        let keymap = Self {
            text,
            outputs,
            codes,
            masks,
        };
        keymap.check(compiled)?;
        Ok(keymap)
    }

    /// The keymap as the compositor reads it: expanded, with nothing left to include.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The keycode of what a key types, when the key types. It is the
    /// keymap's own numbering, an xkb keycode (eight above the evdev one
    /// the protocol's `key` request takes).
    pub fn code(&self, output: &Output) -> Option<Keycode> {
        self.codes.get(output).copied()
    }

    /// The mask of a modifier, as the protocol's `modifiers` takes it.
    pub fn mask(&self, m: Mod) -> u32 {
        self.masks.get(&m).copied().unwrap_or(0)
    }

    /// The mask of every modifier the keymap carries.
    pub fn all_masks(&self) -> u32 {
        Mod::ALL
            .iter()
            .map(|m| self.mask(*m))
            .fold(0, |all, mask| all | mask)
    }

    /// Every key types what it shows, in the compiled keymap.
    fn check(&self, keymap: xkb::Keymap) -> Result<(), Error> {
        let wrong = |what: String| Error::Keymap(format!("{what} does not type what it shows"));
        for (output, code) in &self.codes {
            let (names, _) = keysyms(output).expect("every code is of a key that types");
            for (level, name) in names.split(", ").enumerate() {
                let expected = xkb::keysym_from_name(name, xkb::KEYSYM_NO_FLAGS);
                let typed = keymap
                    .key_get_syms_by_level(*code, 0, level as u32)
                    .first()
                    .copied();
                if typed != Some(expected) {
                    return Err(wrong(format!("{output:?} at level {level}")));
                }
            }
        }
        Ok(())
    }
}

/// The first keycode of the layout's keys: eight is the first one XKB has.
const FIRST_KEYCODE: u32 = 8;

/// The last keycode the keymap holds. The modifier's key lives there, under the layout's
/// keys, so a layout may hold 247 keys that type.
const LAST_KEYCODE: u32 = 255;

/// The names a key types in the keymap, and what it must type when it is checked.
fn keysyms(output: &Output) -> Option<(String, Option<char>)> {
    let name = |character: char| xkb::keysym_get_name(xkb::utf32_to_keysym(character as u32));
    match output {
        Output::Char(character) => {
            let upper = character.to_ascii_uppercase();
            let names = if upper == *character {
                name(*character)
            } else {
                format!("{}, {}", name(*character), name(upper))
            };
            Some((names, Some(*character)))
        }
        Output::Key(name) => Some(((*name).to_owned(), None)),
        Output::Action(Action::Backspace) => Some(("BackSpace".to_owned(), None)),
        Output::Action(Action::Enter) => Some(("Return".to_owned(), None)),
        Output::None
        | Output::Action(
            Action::Shift
            | Action::Ctrl
            | Action::Super
            | Action::Alt
            | Action::Symbols
            | Action::Letters
            | Action::Ext
            | Action::Date
            | Action::Hide,
        ) => None,
    }
}

/// The keymap before its expansion.
fn source(outputs: &[Output], codes: &HashMap<Output, Keycode>) -> String {
    let mut text = String::from("xkb_keymap {\nxkb_keycodes {\n    minimum = 8;\n");
    text.push_str(&format!("    maximum = {LAST_KEYCODE};\n"));
    for (index, output) in outputs.iter().enumerate() {
        if keysyms(output).is_none() {
            continue;
        }
        // A growth past the keymap's capacity left the key unnumbered:
        // the keymap omits it whole, as a key the map never carried.
        let Some(code) = codes.get(output) else {
            continue;
        };
        text.push_str(&format!("    <K{index:03}> = {};\n", code.raw()));
    }
    // A modifier needs a key of its own to exist in the keymap: the
    // four live under the layout's keys, a keycode each.
    let last = LAST_KEYCODE - Mod::ALL.len() as u32 + 1;
    for (index, m) in Mod::ALL.iter().enumerate() {
        text.push_str(&format!("    <{}> = {};\n", m.key(), last + index as u32));
    }
    text.push_str("};\n");
    text.push_str("xkb_types { include \"complete\" };\n");
    text.push_str("xkb_compat { include \"complete\" };\n");
    text.push_str("xkb_symbols {\n");
    for (index, output) in outputs.iter().enumerate() {
        if keysyms(output).is_none() || !codes.contains_key(output) {
            continue;
        }
        if let Some((names, _)) = keysyms(output) {
            text.push_str(&format!("    key <K{index:03}> {{ [ {names} ] }};\n"));
        }
    }
    for m in Mod::ALL {
        text.push_str(&format!(
            "    key <{}> {{ [ {} ] }};\n",
            m.key(),
            m.keysym()
        ));
        text.push_str(&format!(
            "    modifier_map {} {{ <{}> }};\n",
            m.name(),
            m.key()
        ));
    }
    text.push_str("};\n};\n");
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_extended_keymap_numbers_new_characters_and_keeps_the_old() {
        let keymap = Keymap::new(&Layout::qwerty()).unwrap();
        assert!(
            !keymap.has(&Output::Char('\u{1F600}')),
            "an emoji is not a layout key"
        );
        let grown = keymap.extended(&['\u{1F600}', 'a']).unwrap();
        let emoji = grown
            .code(&Output::Char('\u{1F600}'))
            .expect("the emoji is numbered");
        assert_eq!(
            grown.code(&Output::Char('a')),
            keymap.code(&Output::Char('a'))
        );
        assert!(
            u32::from(emoji) > u32::from(keymap.code(&Output::Char('~')).unwrap()),
            "the emoji takes a key after every layout key"
        );
        let grown_twice = grown.extended(&['\u{1F601}', '\u{1F600}']).unwrap();
        assert!(grown_twice.has(&Output::Char('\u{1F601}')));
        assert_eq!(
            grown_twice.code(&Output::Char('\u{1F600}')),
            Some(emoji),
            "the first emoji keeps its key"
        );
    }

    #[test]
    fn every_key_types_what_it_shows_and_the_keymap_stands_alone() {
        let keymap = Keymap::new(&Layout::qwerty()).unwrap();
        for (output, code) in &keymap.codes {
            assert_eq!(keymap.code(output), Some(*code));
            assert!(code.raw() >= FIRST_KEYCODE);
        }
        assert!(keymap.text.contains("xkb_keycodes"), "the text is expanded");
        assert!(
            !keymap.text.contains("include \""),
            "nothing is left to include"
        );
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let again = xkb::Keymap::new_from_string(
            &context,
            keymap.text().to_owned(),
            xkb::KEYMAP_FORMAT_TEXT_V1,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        );
        assert!(
            again.is_some(),
            "the compositor can compile the expanded keymap"
        );
    }

    #[test]
    fn a_letter_key_knows_both_its_cases_and_the_shift_is_the_first_modifier() {
        let keymap = Keymap::new(&Layout::qwerty()).unwrap();
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let compiled = xkb::Keymap::new_from_string(
            &context,
            keymap.text().to_owned(),
            xkb::KEYMAP_FORMAT_TEXT_V1,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
        .unwrap();
        let q = keymap.code(&Output::Char('q')).unwrap();
        let lower = compiled.key_get_syms_by_level(q, 0, 0)[0];
        let upper = compiled.key_get_syms_by_level(q, 0, 1)[0];
        assert_eq!(xkb::keysym_to_utf8(lower), "q");
        assert_eq!(xkb::keysym_to_utf8(upper), "Q");
        assert_eq!(keymap.mask(Mod::Shift) & 1, 1, "shift is the lowest bit");
        assert_eq!(
            keymap.code(&Output::Action(Action::Shift)),
            None,
            "the modifier is no key"
        );
        assert_eq!(keymap.code(&Output::None), None);
    }
}
