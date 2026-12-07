//! A dmenu: the lines a pipe hands `mdrv-launch dmenu`, shown in the box
//! for the process that asked to hear the pick of. A row's pick runs
//! nothing — the line goes back over the socket to the asker, word for
//! word as it came, and the box puts itself away. The box closing
//! without a pick, or another source showing, is a dismissal: the asker
//! answers nothing and leaves with a failing status.

use std::{cell::RefCell, io::Write, os::unix::net::UnixStream, rc::Rc};

use nsh_core::prelude::*;

use crate::{
    config::Config,
    source::{Deed, Row, Source, clean, matching},
};

/// The lines of the ask in flight, and the stream to answer on. The
/// source lives on the engine's thread alone, so the stream needs no
/// lock — a pick, a dismissal and the next ask all happen there.
pub(crate) struct Dmenu {
    lines: Signal<Vec<String>>,
    prompt: Signal<String>,
    answer: RefCell<Option<UnixStream>>,
}

impl Dmenu {
    pub(crate) fn new() -> Rc<Self> {
        Rc::new(Self {
            lines: signal(Vec::new()),
            prompt: signal(String::new()),
            answer: RefCell::new(None),
        })
    }

    /// Takes the asking process in: its prompt, its lines, and the
    /// stream its pick — or its dismissal — is answered on. A new ask
    /// replaces the one before it: the box serves whoever asked last,
    /// and the asker before it hears a dismissal.
    pub(crate) fn ask(&self, prompt: String, lines: Vec<String>, answer: UnixStream) {
        self.prompt.set(prompt);
        self.lines.set(lines);
        *self.answer.borrow_mut() = Some(answer);
    }

    /// Answers nothing: the asking process' `mdrv-launch dmenu` reads
    /// the stream's end and leaves without a line.
    pub(crate) fn dismiss(&self) {
        self.answer.borrow_mut().take();
    }
}

impl Source for Dmenu {
    fn name(&self) -> &str {
        "dmenu"
    }

    fn prompt(&self, _config: &Config) -> String {
        self.prompt.get()
    }

    fn rows(&self, query: &str) -> Vec<Row> {
        // A row shows the line made one word, and answers with the line
        // as it came: a pipe that wrote padded lines hears them padded.
        matching(
            query,
            self.lines
                .get()
                .iter()
                .map(|line| Row::plain(clean(line), Deed::Choose(line.clone())))
                .collect(),
        )
    }

    fn pick(&self, deed: &Deed, _config: &Config) -> bool {
        let Deed::Choose(line) = deed else {
            return false;
        };
        // One line back, then the stream's end: the asker's whole
        // answer. The stream dropping here is what finishes it.
        if let Some(mut answer) = self.answer.borrow_mut().take() {
            let _ = answer.write_all(format!("{line}\n").as_bytes());
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    #[test]
    fn the_lines_are_rows_and_the_pick_answers_the_ask() {
        // The source holds signals: a runtime entered for the test, and
        // a root of its own — the way the box holds the source in its
        // own engine's runtime.
        let runtime = nsh_core::element::Runtime::default();
        let _entered = runtime.enter();
        let (_, ()) = nsh_core::element::create_root(|| {
            let dmenu = Dmenu::new();
            let (mine, mut theirs) = UnixStream::pair().unwrap();
            dmenu.ask(
                "go".to_owned(),
                vec![
                    "one".to_owned(),
                    "two words".to_owned(),
                    "  padded  ".to_owned(),
                ],
                mine,
            );
            assert_eq!(dmenu.prompt(&Config::default()), "go");
            let shown = dmenu.rows("");
            assert_eq!(shown.len(), 3);
            assert_eq!(shown[0].label, "one");
            // A query keeps the lines whose words lie in it.
            let found = dmenu.rows("words");
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].label, "two words");
            // The pick answers the asking process with the line as it came,
            // one line, and puts the box away.
            assert!(dmenu.pick(&shown[2].deed, &Config::default()));
            let mut answer = String::new();
            theirs.read_to_string(&mut answer).unwrap();
            assert_eq!(answer, "  padded  \n");
            // A dismissal answers nothing: the asker reads the stream's end.
            let (mine, mut theirs) = UnixStream::pair().unwrap();
            dmenu.ask("again".to_owned(), vec!["only".to_owned()], mine);
            dmenu.dismiss();
            let mut answer = String::new();
            theirs.read_to_string(&mut answer).unwrap();
            assert_eq!(answer, "");
        });
    }
}
