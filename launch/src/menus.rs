//! The settings' menus: a source each. A menu is rows written in the
//! settings — a label and the line picking it runs —, rows a function of
//! the settings computes at every open, or the lines a command lists,
//! each run through a line of the settings when picked: a wallpaper
//! picker, a power menu, anything a shell line can do or list.

use std::{
    io::Read,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use nsh_core::prelude::*;

use crate::{
    config,
    config::Config,
    source::{Deed, Key, Preview, Row, Source, matching},
};

/// What a listed row's line is: a template with `{label}` and
/// `{payload}` standing for the row's words, or a function of the
/// settings, called with them at the pick.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Run {
    Template(String),
    Computed,
}

/// A menu of the settings.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Menu {
    /// Its name: the switcher's and the socket's word for it.
    pub(crate) name: String,
    /// The prompt before the line being typed at; the name and a colon
    /// when the settings give none.
    pub(crate) prompt: Option<String>,
    /// Where the menu's rows come from.
    pub(crate) rows: MenuRows,
    /// The command whose lines are the rows.
    pub(crate) list: Option<String>,
    /// The shell line a listed row runs, `{label}` and `{payload}`
    /// standing for the row's — or the function of the settings that
    /// answers with it at the pick.
    pub(crate) run: Option<Run>,
    /// The lines a listed row runs for the keys beyond Enter, each a
    /// template or a function like [`Menu::run`].
    pub(crate) alt_runs: Vec<(Key, Run)>,
    /// The keys whose lines leave the box open after they run.
    pub(crate) keep_open: Vec<Key>,
    /// Whether the listed rows carry their payload as the picture the
    /// preview window shows.
    pub(crate) preview: bool,
}

/// Where a menu's rows come from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MenuRows {
    /// The rows written in the settings.
    Written(Vec<Written>),
    /// The settings call a function for them at every open; the box
    /// asks the parser ([`config::call_rows`]), which reads and runs
    /// the file again, the way a menu's `list` command is run again.
    Computed,
}

/// A row written in the settings.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Written {
    /// What the row shows.
    pub(crate) label: String,
    /// More a query may match, shown nowhere.
    pub(crate) keywords: String,
    /// The shell line picking the row runs.
    pub(crate) run: String,
    /// The shell lines the row's other keys run, beyond `run`.
    pub(crate) alternates: Vec<(Key, String)>,
}

impl Menu {
    /// The prompt: the settings' or the name's.
    pub(crate) fn prompt(&self) -> String {
        self.prompt
            .clone()
            .unwrap_or_else(|| format!("{}:", self.name))
    }
}

/// How long a menu's list may take.
const LISTED_WITHIN: Duration = Duration::from_secs(3);

/// A menu's list as the box has it.
#[derive(Clone, Debug, PartialEq)]
enum Listing {
    /// Being made: the menu opened, the command has not answered.
    Making,
    /// The command's lines.
    Made(Vec<String>),
    /// Why it could not be made.
    Failed(String),
}

/// A menu of the settings, as a source.
pub(crate) struct MenuSource {
    menu: Menu,
    listing: Signal<Listing>,
    /// The rows the settings' function computed at the last open, or its
    /// failure. A menu of written rows computes none.
    computed: Signal<Result<Vec<Written>, String>>,
    /// Counts the opens: a list made for an open that went is dropped.
    opens: Signal<u64>,
}

impl MenuSource {
    /// The source of `menu`.
    pub(crate) fn new(menu: Menu) -> Self {
        Self {
            menu,
            listing: signal(Listing::Making),
            computed: signal(Ok(Vec::new())),
            opens: signal(0),
        }
    }
}

impl Source for MenuSource {
    fn name(&self) -> &str {
        &self.menu.name
    }

    fn prompt(&self, _config: &Config) -> String {
        self.menu.prompt()
    }

    fn rows(&self, query: &str) -> Vec<Row> {
        let own = match &self.menu.rows {
            MenuRows::Written(written) => written
                .iter()
                .map(|written| written_row(written, &self.menu.keep_open))
                .collect::<Vec<_>>(),
            MenuRows::Computed => match self.computed.get() {
                Ok(written) => written
                    .iter()
                    .map(|written| written_row(written, &self.menu.keep_open))
                    .collect(),
                Err(why) => vec![Row::plain(why, Deed::None)],
            },
        };
        let listed = match self.listing.get() {
            Listing::Making => vec![Row::plain("…", Deed::None)],
            Listing::Made(lines) => lines
                .iter()
                .filter_map(|line| {
                    listed_row(
                        line,
                        self.menu.run.as_ref(),
                        &self.menu.alt_runs,
                        &self.menu.name,
                        &self.menu.keep_open,
                        self.menu.preview,
                    )
                })
                .collect(),
            Listing::Failed(why) => vec![Row::plain(why, Deed::None)],
        };
        matching(query, own.into_iter().chain(listed).collect())
    }

    // A list is made on every open: whatever it lists is listed as it is
    // now (a wallpaper added since, a device gone).
    /// A listed row's [`Deed::Computed`] is this menu's to pick: the
    /// file is read again and the function called with the row's
    /// words — what it says now, not what it said when the box
    /// opened.
    fn pick(&self, deed: &Deed, config: &Config) -> bool {
        let Deed::Computed {
            menu,
            key,
            label,
            payload,
            shown,
        } = deed
        else {
            return crate::source::pick_deed(deed, config);
        };
        let line = match crate::config::call_run(menu, label, payload, shown.as_deref()) {
            Ok(line) => line,
            Err(e) => {
                log::error!("the `run` of `{menu}` ({key:?}): {}", e.message);
                return false;
            }
        };
        crate::apps::shell(&line)
            .inspect_err(|e| log::error!("running `{line}`: {e}"))
            .is_ok()
    }

    fn opened(&self) {
        // A computed menu's function runs as the box opens: the settings
        // are read and run again, a few ms of the engine on this thread,
        // the way a `list` command is run again.
        if matches!(self.menu.rows, MenuRows::Computed) {
            self.computed.set(compute(&self.menu));
        }
        let Some(command) = self.menu.list.clone() else {
            return;
        };
        self.listing.set(Listing::Making);
        let mark = self.opens.get_untracked().wrapping_add(1);
        self.opens.set(mark);
        let (listing, opens) = (self.listing, self.opens);
        spawn(async move {
            let made = nsh_core::element::blocking(move || list(&command)).await;
            // A list made for an open that went is dropped.
            if opens.get_untracked() != mark {
                return;
            }
            listing.set(match made {
                Ok(Ok(lines)) => Listing::Made(lines),
                Ok(Err(why)) => Listing::Failed(why),
                Err(e) => Listing::Failed(e.to_string()),
            });
        });
    }
}

/// A row of the settings as the box shows it: the label, the keywords
/// to match, and the line picking it runs.
fn written_row(written: &Written, keep_open: &[Key]) -> Row {
    let mut row = Row::new(
        written.label.clone(),
        None,
        &written.keywords,
        Deed::Shell(written.run.clone()),
    );
    for (key, line) in &written.alternates {
        row = row.on(*key, Deed::Shell(line.clone()));
    }
    row.kept(keep_open)
}

/// The rows the menu's function computes: the settings are read and run
/// again, or why they could not be.
fn compute(menu: &Menu) -> Result<Vec<Written>, String> {
    let path = config::path().ok_or_else(|| "the settings' directory is not known".to_owned())?;
    config::call_rows(&path, &menu.name).map_err(|e| e.message)
}

/// One line of a list as a row: `label<TAB>payload<TAB>preview` — the
/// payload the whole line when there is no tab — run through `run`. A
/// blank line is no row. A menu that asks for previews shows the third
/// field, or the payload when there is no third ([`Preview::Image`]):
/// a thumbnail, when the payload is a file too big to load whole at
/// every hold.
fn listed_row(
    line: &str,
    run: Option<&Run>,
    alt_runs: &[(Key, Run)],
    menu: &str,
    keep_open: &[Key],
    preview: bool,
) -> Option<Row> {
    // An optional third field: the picture the preview window shows —
    // a thumbnail, when the payload itself is a file too big to load
    // at every hold. Without it the payload stands in.
    let mut fields = line.split('\t').map(str::trim).filter(|f| !f.is_empty());
    let (label, payload, shown) = match (fields.next(), fields.next(), fields.next()) {
        (Some(label), Some(payload), shown) => (label, payload, shown),
        (Some(word), None, None) => (word, word, None),
        _ => return None,
    };
    let deed = row_deed(run, menu, Key::Enter, label, payload, shown);
    let mut row = Row::plain(label, deed);
    for (key, alt) in alt_runs {
        let deed = row_deed(Some(alt), menu, *key, label, payload, shown);
        row = row.on(*key, deed);
    }
    let row = row.kept(keep_open);
    Some(match preview {
        true => row.with_preview(Preview::Image(shown.unwrap_or(payload).to_owned())),
        false => row,
    })
}

/// The deed a listed row carries for one key's `run`: the template
/// filled with the row's words, or the ask that calls the settings'
/// function at the pick.
fn row_deed(
    run: Option<&Run>,
    menu: &str,
    key: Key,
    label: &str,
    payload: &str,
    shown: Option<&str>,
) -> Deed {
    match run {
        Some(Run::Template(line)) => Deed::Shell(fill(line, label, payload)),
        Some(Run::Computed) | None => Deed::Computed {
            menu: menu.to_owned(),
            key,
            label: label.to_owned(),
            payload: payload.to_owned(),
            shown: shown.map(str::to_owned),
        },
    }
}

/// `run` with `{label}` and `{payload}` standing for the row's, each
/// quoted as the one shell word it is: a path with a space or a quote in
/// it stays one argument.
pub(crate) fn fill(run: &str, label: &str, payload: &str) -> String {
    let mut line = String::with_capacity(run.len() + label.len() + payload.len() + 16);
    let mut rest = run;
    loop {
        let next = [rest.find("{label}"), rest.find("{payload}")]
            .into_iter()
            .flatten()
            .min();
        let Some(at) = next else {
            break;
        };
        line.push_str(&rest[..at]);
        let label_here = rest[at..].starts_with("{label}");
        line.push_str(&quoted(if label_here { label } else { payload }));
        rest = &rest[at + if label_here { 7 } else { 9 }..];
    }
    line.push_str(rest);
    line
}

/// `word` as one quoted shell word.
pub(crate) fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// The lines `command` prints, or why it could not: a command that
/// fails, or one that takes longer than [`LISTED_WITHIN`].
fn list(command: &str) -> Result<Vec<String>, String> {
    list_within(command, LISTED_WITHIN)
}

/// [`list`], with the wait of the caller's choosing.
fn list_within(command: &str, within: Duration) -> Result<Vec<String>, String> {
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(command)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("`{command}`: {e}"))?;
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let printer = std::thread::spawn(move || {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let _ = stdout.read_to_end(&mut out);
        let _ = stderr.read_to_end(&mut err);
        (out, err)
    });
    let deadline = Instant::now() + within;
    while !printer.is_finished() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!(
                "`{command}` took longer than {}s",
                within.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let status = child.wait().map_err(|e| format!("`{command}`: {e}"))?;
    let (out, err) = printer.join().unwrap_or_else(|_| (Vec::new(), Vec::new()));
    if !status.success() {
        let said = String::from_utf8_lossy(&err);
        let why = said
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
            .trim()
            .to_owned();
        return Err(if why.is_empty() {
            format!("`{command}` ended with {status}")
        } else {
            why
        });
    }
    Ok(String::from_utf8_lossy(&out)
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listed_line_is_a_label_and_a_payload() {
        let row = listed_row(
            "shore.jxl · mist\t/x/b/shore.jxl",
            Some(&Run::Template("hypr-wp {payload}".to_owned())),
            &[],
            "wp",
            &[],
            false,
        )
        .unwrap();
        assert_eq!(row.label, "shore.jxl · mist");
        assert_eq!(row.detail, None);
        assert_eq!(row.deed, Deed::Shell("hypr-wp '/x/b/shore.jxl'".to_owned()));
        // No tab: the whole line is the payload, quoted.
        let row = listed_row(
            "/x/b/unsplash cPcc.avif",
            Some(&Run::Template("hypr-wp {payload}".to_owned())),
            &[],
            "wp",
            &[],
            false,
        )
        .unwrap();
        assert_eq!(row.label, "/x/b/unsplash cPcc.avif");
        assert_eq!(
            row.deed,
            Deed::Shell("hypr-wp '/x/b/unsplash cPcc.avif'".to_owned())
        );
        // A tab and nothing past it: the label stands for both.
        // A third field: the preview shows it, the run still takes the
        // payload.
        let row = listed_row(
            "shore\t/x/w/shore.jxl\t/x/t/shore.png",
            Some(&Run::Template("hypr-wp {payload}".to_owned())),
            &[],
            "wp",
            &[],
            true,
        )
        .unwrap();
        assert_eq!(row.deed, Deed::Shell("hypr-wp '/x/w/shore.jxl'".to_owned()));
        assert_eq!(
            row.preview,
            Some(Preview::Image("/x/t/shore.png".to_owned()))
        );
        // A menu without previews carries none, third field or not.
        let row = listed_row(
            "shore\t/x/w/shore.jxl\t/x/t/shore.png",
            Some(&Run::Template("hypr-wp {payload}".to_owned())),
            &[],
            "wp",
            &[],
            false,
        )
        .unwrap();
        assert_eq!(row.preview, None);
        let row = listed_row(
            "only a label\t",
            Some(&Run::Template("echo {payload}".to_owned())),
            &[],
            "wp",
            &[],
            false,
        )
        .unwrap();
        assert_eq!(row.deed, Deed::Shell("echo 'only a label'".to_owned()));
        assert!(
            listed_row(
                "  \t  ",
                Some(&Run::Template("echo".to_owned())),
                &[],
                "wp",
                &[],
                false
            )
            .is_none(),
            "a blank line is no row"
        );
    }

    #[test]
    fn a_listed_row_carries_the_keys_beyond_enter() {
        let row = listed_row(
            "shore\t/x/w/shore.jxl",
            Some(&Run::Template("wp {payload}".to_owned())),
            &[(Key::Tab, Run::Template("wl-copy {payload}".to_owned()))],
            "wp",
            &[],
            false,
        )
        .unwrap();
        assert_eq!(
            row.deed_for(Key::Tab),
            Deed::Shell("wl-copy '/x/w/shore.jxl'".to_owned())
        );
        assert_eq!(
            row.deed_for(Key::Enter),
            Deed::Shell("wp '/x/w/shore.jxl'".to_owned())
        );
        // No line for the key: nothing, and the box stays.
        assert_eq!(row.deed_for(Key::ControlEnter), Deed::None);
    }

    #[test]
    fn placeholders_stand_for_quoted_words() {
        assert_eq!(
            fill("wp {payload} -p", "a", "it's here"),
            "wp 'it'\\''s here' -p"
        );
        assert_eq!(fill("{label} {payload}", "L", "P"), "'L' 'P'");
        assert_eq!(fill("no placeholder", "L", "P"), "no placeholder");
        // A label that spells a placeholder is not filled again.
        assert_eq!(fill("{label}", "{payload}", "P"), "'{payload}'");
        // The shell's own braces stay.
        assert_eq!(
            fill("echo ${HOME} {1..3} {payload}", "L", "P"),
            "echo ${HOME} {1..3} 'P'"
        );
        // Two of one kind.
        assert_eq!(fill("{payload}{payload}", "L", "P"), "'P''P'");
    }

    #[test]
    fn a_list_is_the_command_s_lines() {
        let lines = list_within("printf 'a\\t1\\n\\n  \\nb\\n'", Duration::from_secs(5)).unwrap();
        assert_eq!(lines, ["a\t1", "b"]);
        let why = list_within("echo nope >&2; exit 3", Duration::from_secs(5)).unwrap_err();
        assert_eq!(why, "nope", "the last line it said");
        let why = list_within("exit 3", Duration::from_secs(5)).unwrap_err();
        assert!(why.contains("ended with"), "{why}");
        let why = list_within("sleep 5", Duration::from_millis(200)).unwrap_err();
        assert!(why.contains("took longer than 0s"), "{why}");
    }
}
