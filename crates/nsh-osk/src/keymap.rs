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

/// The keymap of a layout: the text the compositor reads, and the keycode of every key.
#[derive(Debug, Clone)]
pub struct Keymap {
    text: String,
    codes: HashMap<Output, Keycode>,
    shift: u32,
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
        let keymap = Self {
            text,
            codes,
            shift: compiled.mod_get_index("Shift"),
        };
        if keymap.shift == u32::MAX {
            return Err(Error::Keymap("the keymap has no Shift modifier".to_owned()));
        }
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

    /// The mask of the shift modifier, as the protocol's `modifiers` takes it.
    pub fn shift_mask(&self) -> u32 {
        1 << self.shift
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
        Output::Action(Action::Backspace) => Some(("BackSpace".to_owned(), None)),
        Output::Action(Action::Enter) => Some(("Return".to_owned(), None)),
        Output::None
        | Output::Action(Action::Shift | Action::Symbols | Action::Letters | Action::Hide) => None,
    }
}

/// The keymap before its expansion.
fn source(outputs: &[Output], codes: &HashMap<Output, Keycode>) -> String {
    let mut text = String::from("xkb_keymap {\nxkb_keycodes {\n    minimum = 8;\n");
    text.push_str(&format!("    maximum = {LAST_KEYCODE};\n"));
    for (index, output) in outputs.iter().enumerate() {
        if keysyms(output).is_some() {
            text.push_str(&format!("    <K{index:03}> = {};\n", codes[output].raw()));
        }
    }
    // The modifier needs a key of its own to exist in the keymap.
    text.push_str(&format!("    <LFSH> = {LAST_KEYCODE};\n}};\n"));
    text.push_str("xkb_types { include \"complete\" };\n");
    text.push_str("xkb_compat { include \"complete\" };\n");
    text.push_str("xkb_symbols {\n");
    for (index, output) in outputs.iter().enumerate() {
        if let Some((names, _)) = keysyms(output) {
            text.push_str(&format!("    key <K{index:03}> {{ [ {names} ] }};\n"));
        }
    }
    text.push_str("    key <LFSH> { [ Shift_L ] };\n");
    text.push_str("    modifier_map Shift { <LFSH> };\n");
    text.push_str("};\n};\n");
    text
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(keymap.shift_mask() & 1, 1, "shift is the lowest bit");
        assert_eq!(
            keymap.code(&Output::Action(Action::Shift)),
            None,
            "the modifier is no key"
        );
        assert_eq!(keymap.code(&Output::None), None);
    }
}
