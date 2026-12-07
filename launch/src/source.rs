//! What the launcher lists: sources of rows. The desktop's applications
//! are one, the compositor's windows another, every menu of the
//! settings one more, and the lines a pipe hands `mdrv-launch dmenu`
//! one more still. The box asks whichever is active the same things
//! — its prompt, the rows matching what is typed, and what a picked row
//! does — so one more source is one more file and one line in
//! [`Sources::build`].
//!
//! A row is words alone: a label, a smaller detail after it when the
//! source knows more (a window's class and workspace), and the deed
//! picking it does. Every row is matched the same way ([`score`]).

use std::{rc::Rc, sync::Arc};

use crate::{apps::Apps, config::Config, dmenu::Dmenu, menus::MenuSource, windows::Windows};

/// What picking a row does. A source that lists only [`Deed::App`] and
/// [`Deed::Shell`] rows needs no `pick` of its own; a source with other
/// deeds picks them itself.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Deed {
    /// Starts the application.
    App(crate::apps::Entry),
    /// Brings the window at the address (`0x…`) to the front.
    Focus(String),
    /// Runs the line through the shell.
    Shell(String),
    /// Runs the menu's `run` function at the pick: the settings are
    /// read again and the function called with the row's words. The
    /// menu's name says whose `run` it is, the key which line asked.
    Computed {
        menu: String,
        key: Key,
        label: String,
        payload: String,
        shown: Option<String>,
    },
    /// A dmenu row's line: handed back to the process that asked, and
    /// nothing runs.
    Choose(String),
    /// Makes the source of that name the active one (the switcher's rows).
    Switch(String),
    /// Nothing: a row that only speaks — a list still being made, or one
    /// that failed.
    None,
}

/// What a row shows in the preview window, across the box, while the
/// keys hold it: a picture's file, or a theme icon by name.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Preview {
    /// The picture at this path — a menu row's payload, read only from
    /// the directories `preview_roots` grants.
    Image(String),
    /// A theme icon by its name: an entry's `Icon`, a window's class.
    /// An `svg` icon does not raster, and shows nothing.
    Icon(String),
}

/// The key pressed on a held row: `Enter` asks for the row's own
/// deed, the rest for an alternate one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Enter,
    ControlEnter,
    ShiftEnter,
    AltEnter,
    Tab,
}

/// One row of a source's list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    /// The row's words.
    pub(crate) label: String,
    /// Smaller words after the label, in the muted color: what else the
    /// source knows, or none.
    pub(crate) detail: Option<String>,
    /// What a query is matched against, lowercase: the label, the detail
    /// and the source's keywords.
    pub(crate) search: String,
    /// What picking the row does.
    pub(crate) deed: Deed,
    /// What the preview window shows while the keys hold the row, or
    /// none.
    pub(crate) preview: Option<Preview>,
    /// What the row does for the keys beyond Enter, or none.
    pub(crate) alternates: Vec<(Key, Deed)>,
    /// The keys whose deeds leave the box open after they run, or
    /// none.
    pub(crate) keeps: Vec<Key>,
}

impl Row {
    /// A row of `label` and `detail`, matched against both and against
    /// `keywords`, doing `deed` when picked. The words are made one line
    /// first ([`clean`]).
    pub(crate) fn new(
        label: impl Into<String>,
        detail: Option<String>,
        keywords: &str,
        deed: Deed,
    ) -> Self {
        let label = clean(&label.into());
        let detail = detail
            .as_deref()
            .map(clean)
            .filter(|detail| !detail.is_empty());
        let search =
            format!("{label} {} {keywords}", detail.as_deref().unwrap_or("")).to_lowercase();
        Self {
            label,
            detail,
            search,
            deed,
            preview: None,
            alternates: Vec::new(),
            keeps: Vec::new(),
        }
    }

    /// A row of `label` alone, doing `deed` when picked.
    pub(crate) fn plain(label: impl Into<String>, deed: Deed) -> Self {
        Self::new(label, None, "", deed)
    }

    /// What the preview window shows while the keys hold the row.
    pub(crate) fn with_preview(mut self, preview: Preview) -> Self {
        self.preview = Some(preview);
        self
    }

    /// What the row does when `key` is pressed on it, beyond its own
    /// deed.
    pub(crate) fn on(mut self, key: Key, deed: Deed) -> Self {
        self.alternates.push((key, deed));
        self
    }

    /// The keys whose deeds leave the box open after they run.
    pub(crate) fn kept(mut self, keys: &[Key]) -> Self {
        self.keeps = keys.to_vec();
        self
    }

    /// Whether the key's deed leaves the box open after it runs.
    pub(crate) fn keeps(&self, key: Key) -> bool {
        self.keeps.contains(&key)
    }

    /// The deed the key asks of the row: its own for `Enter`, else the
    /// alternate carrying the key, else nothing — nothing closes
    /// nothing.
    pub(crate) fn deed_for(&self, key: Key) -> Deed {
        match key {
            Key::Enter => self.deed.clone(),
            _ => self
                .alternates
                .iter()
                .find(|(at, _)| *at == key)
                .map(|(_, deed)| deed.clone())
                .unwrap_or(Deed::None),
        }
    }
}

/// A source of rows: all the box knows of what it lists. A source lives
/// on the engine's thread with the box (the compositor's handle it may
/// hold is not one to cross threads with).
pub(crate) trait Source {
    /// Its name — the word the socket (`mdrv-launch show windows`) and the
    /// switcher know it by.
    fn name(&self) -> &str;

    /// The prompt before the line being typed at.
    fn prompt(&self, config: &Config) -> String;

    /// The rows matching `query`, best first. Called in a tracking scope:
    /// whatever it reads, the box follows.
    fn rows(&self, query: &str) -> Vec<Row>;

    /// What the source does whenever it opens: the applications are read
    /// again, a menu's list is made.
    fn opened(&self) {}

    /// The row the keys hold when the source opens with nothing typed:
    /// the best match, or the one after it — a window switcher's, since
    /// the window in front needs no switch.
    fn opening_hold(&self) -> usize {
        0
    }

    /// Does what the picked `deed` says; `false` when it could not,
    /// and the box stays.
    fn pick(&self, deed: &Deed, config: &Config) -> bool {
        pick_deed(deed, config)
    }
}

/// What a deed says, for the sources that carry no deeds of their own:
/// [`Deed::Computed`] is a menu's listed row's, and the menu's source
/// picks that itself.
pub(crate) fn pick_deed(deed: &Deed, config: &Config) -> bool {
    match deed {
        Deed::App(entry) => crate::apps::run(entry, &config.terminal)
            .inspect_err(|e| log::error!("running {}: {e}", entry.name))
            .is_ok(),
        Deed::Shell(line) => crate::apps::shell(line)
            .inspect_err(|e| log::error!("running `{line}`: {e}"))
            .is_ok(),
        // Never listed for it: a source with other deeds picks its own.
        _ => false,
    }
}

/// A source, shared by every part of the box.
pub(crate) type Shared = Rc<dyn Source>;

/// Every source the launcher has, the applications first. Two are equal
/// when they were built from the same settings — a signal holds these,
/// and a menu's line edited is a change.
#[derive(Clone)]
pub(crate) struct Sources {
    from: Arc<Config>,
    all: Vec<Shared>,
    /// The dmenu's ask in flight, if the socket carries one.
    dmenu: Rc<Dmenu>,
}

impl PartialEq for Sources {
    fn eq(&self, other: &Self) -> bool {
        self.from == other.from
    }
}

impl Sources {
    /// The source a plain open (`mdrv-launch toggle`) shows.
    pub(crate) const DEFAULT: &str = "apps";

    /// The sources of `config`: the applications, the dmenu's ask, the
    /// compositor's windows when there is a compositor, and every menu
    /// the settings name.
    pub(crate) fn build(config: &Config, hypr: Option<Rc<nsh_hyprland::Hyprland>>) -> Self {
        let dmenu = Dmenu::new();
        let mut all: Vec<Shared> = vec![Rc::new(Apps::new()), dmenu.clone()];
        if let Some(hypr) = hypr {
            all.push(Rc::new(Windows::new(hypr)));
        }
        all.extend(
            config
                .menus
                .iter()
                .cloned()
                .map(|menu| Rc::new(MenuSource::new(menu)) as Shared),
        );
        Self {
            from: Arc::new(config.clone()),
            all,
            dmenu,
        }
    }

    /// The dmenu, the source whose lines the socket's asks fill and
    /// whose pick answers the asking process.
    pub(crate) fn dmenu(&self) -> Rc<Dmenu> {
        self.dmenu.clone()
    }

    /// The source of that name, if there is one.
    pub(crate) fn get(&self, name: &str) -> Option<Shared> {
        self.all
            .iter()
            .find(|source| source.name() == name)
            .cloned()
    }

    /// Every source, in the order the switcher lists them.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Shared> {
        self.all.iter()
    }
}

/// The switcher's rows — every source by name, its prompt as the detail —
/// matching `after`, the query past its `/`.
pub(crate) fn switcher(after: &str, sources: &Sources, config: &Config) -> Vec<Row> {
    matching(
        after,
        sources
            .iter()
            .map(|source| {
                Row::new(
                    source.name(),
                    Some(source.prompt(config)),
                    "",
                    Deed::Switch(source.name().to_owned()),
                )
            })
            .collect(),
    )
}

/// How well a query lies in a row's text: the lower the better, rows of
/// one rank keeping their source's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Rank {
    /// The query's words' grades, summed: `0` a word the text starts
    /// with, `1` one a word of the text starts with, `2` one found
    /// anywhere in it, `3` one whose letters sit in order in it.
    pub(crate) grades: u8,
    /// Where the earliest of the query's words starts.
    start: usize,
}

/// `text`'s rank for `query` — lowercase text, any query; every word of
/// the query must be found — or `None` when one is missing.
pub(crate) fn score(query: &str, text: &str) -> Option<Rank> {
    let mut rank = Rank {
        grades: 0,
        start: usize::MAX,
    };
    for word in query.split_whitespace() {
        let (grade, start) = grade(word, text)?;
        rank.grades = rank.grades.saturating_add(grade);
        rank.start = rank.start.min(start);
    }
    Some(Rank {
        start: if rank.start == usize::MAX {
            0
        } else {
            rank.start
        },
        ..rank
    })
}

/// One word's grade in a lowercase text, and where it was found.
fn grade(word: &str, text: &str) -> Option<(u8, usize)> {
    if text.starts_with(word) {
        return Some((0, 0));
    }
    if let Some(at) = at_word_start(word, text) {
        return Some((1, at));
    }
    if let Some(at) = text.find(word) {
        return Some((2, at));
    }
    // A subsequence: every letter of the word in order in the text. The
    // first letter's place is the match's start.
    let mut letters = word.chars();
    let start = text.find(letters.next()?)?;
    let mut rest = &text[start..];
    for letter in letters {
        let width = rest.chars().next()?.len_utf8();
        rest = &rest[width..];
        rest = &rest[rest.find(letter)?..];
    }
    Some((3, start))
}

/// Where `word` starts a word of `text`: at its very start, or after a
/// character that is not a letter or a digit (a space, a dot in a class's
/// name, the detail's separator).
fn at_word_start(word: &str, text: &str) -> Option<usize> {
    text.char_indices()
        .filter(|(at, _)| *at == 0 || !text[..*at].ends_with(char::is_alphanumeric))
        .find_map(|(at, _)| text[at..].starts_with(word).then_some(at))
}

/// `rows` that match `query`, best first; an empty query keeps their order.
pub(crate) fn matching(query: &str, rows: Vec<Row>) -> Vec<Row> {
    let query = query.trim().to_lowercase();
    let mut found: Vec<(Rank, Row)> = rows
        .into_iter()
        .filter_map(|row| score(&query, &row.search).map(|rank| (rank, row)))
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, row)| row).collect()
}

/// The words a row shows, made one line: control and invisible
/// characters gone (a title's zero-width spaces, a stray escape), runs of
/// blanks one space, nothing at either end.
pub(crate) fn clean(words: &str) -> String {
    let mut one = String::with_capacity(words.len());
    let mut blanks = false;
    for kept in words.chars().filter(|c| !unseen(*c)) {
        if kept.is_whitespace() {
            blanks = true;
            continue;
        }
        if blanks && !one.is_empty() {
            one.push(' ');
        }
        blanks = false;
        one.push(kept);
    }
    one
}

/// A character no row should show: a control one that is not a blank,
/// or one that takes no room (a zero-width space, a soft hyphen).
fn unseen(c: char) -> bool {
    (c.is_control() && !c.is_whitespace())
        || matches!(
            c,
            '\u{00AD}' | '\u{200B}'..='\u{200F}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}'
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(names: &[&str]) -> Vec<Row> {
        names
            .iter()
            .map(|name| Row::plain(*name, Deed::None))
            .collect()
    }

    fn labels(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.label.as_str()).collect()
    }

    #[test]
    fn a_row_is_matched_by_its_label_its_detail_and_its_keywords() {
        let row = Row::new(
            "PRIVORA 2027 — Mozilla Firefox",
            Some("2 · firefox".to_owned()),
            "Navigator",
            Deed::None,
        );
        assert_eq!(
            score("priv", &row.search),
            Some(Rank {
                grades: 0,
                start: 0
            })
        );
        assert_eq!(
            score("firefox", &row.search),
            Some(Rank {
                grades: 1,
                start: row.search.find("firefox").unwrap()
            }),
            "by the detail as by the label"
        );
        assert_eq!(
            score("nav", &row.search),
            Some(Rank {
                grades: 1,
                start: row.search.find("navigator").unwrap()
            }),
            "and by its keywords"
        );
        assert_eq!(score("editor", &row.search), None);
    }

    #[test]
    fn words_are_ranked_by_how_they_lie_in_the_text() {
        // Starts the text; starts a word; lies anywhere; letters in order.
        assert_eq!(grade("note", "notebook"), Some((0, 0)));
        assert_eq!(grade("owl", "night owl"), Some((1, 6)));
        assert_eq!(grade("ight", "night owl"), Some((2, 1)));
        assert_eq!(grade("ngol", "night owl"), Some((3, 0)));
        assert_eq!(grade("zzz", "night owl"), None);
        // A dot, a dash and a space all start a word.
        assert_eq!(grade("mozilla", "org.mozilla.firefox"), Some((1, 4)));
        assert_eq!(grade("oss", "code-oss"), Some((1, 5)));
    }

    #[test]
    fn every_word_of_a_query_must_be_found() {
        let row = Row::new(
            "hypr-nospecial-kitty-herdr",
            Some("1 · kitty".to_owned()),
            "",
            Deed::None,
        );
        assert!(score("kitty herdr", &row.search).is_some());
        assert!(
            score("  kitty   herdr ", &row.search).is_some(),
            "blanks around do not matter"
        );
        assert_eq!(score("kitty firefox", &row.search), None);
        // The earliest of the words is where the match is said to start.
        assert_eq!(
            score("herdr hypr", &row.search).map(|rank| rank.start),
            Some(0)
        );
    }

    #[test]
    fn queries_rank_prefixes_over_words_over_letters() {
        let found = matching(
            "no",
            rows(&["Knights of the Keyboard", "Night Owl", "Notebook"]),
        );
        assert_eq!(
            labels(&found),
            ["Notebook", "Night Owl", "Knights of the Keyboard"],
            "the prefix, then the letters in order from the start, then from further in"
        );
        let found = matching("ntowl", rows(&["Night Owl", "Notebook"]));
        assert_eq!(
            labels(&found),
            ["Night Owl"],
            "letters in order still find it"
        );
        assert!(matching("zzz", rows(&["Night Owl"])).is_empty());
        // A word found anywhere outranks one whose letters merely sit in order.
        let found = matching("oto", rows(&["Notebook", "Photo Booth"]));
        assert_eq!(labels(&found), ["Photo Booth", "Notebook"]);
    }

    #[test]
    fn an_empty_query_keeps_the_source_s_order() {
        let found = matching("", rows(&["Zebra", "apple", "Mango"]));
        assert_eq!(labels(&found), ["Zebra", "apple", "Mango"]);
    }

    #[test]
    fn words_are_made_one_line_without_the_invisible() {
        assert_eq!(
            clean("  a \n\t run  of \u{200B}blanks  "),
            "a run of blanks"
        );
        assert_eq!(clean("soft\u{00AD}hyphen"), "softhyphen");
        assert_eq!(clean(" \u{200D} "), "");
        assert_eq!(clean("tab\there"), "tab here");
    }

    #[test]
    fn a_row_s_detail_is_its_words_when_it_has_them() {
        let row = Row::new("Kitty", Some("  ".to_owned()), "", Deed::None);
        assert_eq!(row.detail, None, "a blank detail is none");
        assert_eq!(row.search, "kitty  ");
    }
}
