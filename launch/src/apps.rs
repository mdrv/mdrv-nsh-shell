//! The desktop's applications, as the `xdg` menu would list them: the
//! `.desktop` files of the standard data directories, read as text only —
//! a name and what runs it — listed by the box as one types, and run
//! through the shell when chosen. Icons and the file's own keywords
//! come along; no localization tables: the launcher is a run box, not
//! a menu.

use std::{
    cmp::Ordering,
    collections::HashMap,
    ffi::OsStr,
    path::{Path, PathBuf},
    process,
};

use nsh_core::prelude::*;

use crate::{
    config::Config,
    source::{Deed, Key, Preview, Row, Source, matching},
};

/// One application the launcher can run.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    /// What the list shows.
    pub(crate) name: String,
    /// The `.desktop` file's `Exec` line, field codes still in.
    pub(crate) exec: String,
    /// Whether the entry asks for a terminal (`Terminal=true`).
    pub(crate) terminal: bool,
    /// The theme icon's name the entry names (`Icon=`), or none.
    pub(crate) icon: String,
    /// What the entry is beyond its name (`GenericName`), shown as the
    /// row's detail and matched when one types.
    pub(crate) summary: String,
    /// The words the entry names itself by (`Keywords=`), matched when
    /// one types, never shown.
    pub(crate) keywords: String,
}

/// Reads every application of the standard data directories, one `Entry`
/// per `.desktop` file a launcher should show. The same name read twice
/// keeps the last reading (the later directory in the search order is the
/// user's own).
pub(crate) fn scan() -> Vec<Entry> {
    let mut found: HashMap<String, Entry> = HashMap::new();
    for dir in data_dirs() {
        let Ok(files) = std::fs::read_dir(dir.join("applications")) else {
            continue;
        };
        for file in files.flatten() {
            let path = file.path();
            if path.extension() != Some(OsStr::new("desktop")) {
                continue;
            }
            let Some(entry) = read(&path) else {
                continue;
            };
            found.insert(entry.name.to_lowercase(), entry);
        }
    }
    let mut entries: Vec<Entry> = found.into_values().collect();
    entries.sort_by(rank_name);
    entries
}

/// The directories whose `applications/` hold `.desktop` files: the
/// user's data directory, then `XDG_DATA_DIRS` (its usual value when the
/// machine says nothing).
fn data_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("XDG_DATA_HOME") {
        dirs.push(PathBuf::from(home));
    } else if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join(".local/share"));
    }
    let system = std::env::var_os("XDG_DATA_DIRS")
        .map(|dirs| {
            std::env::split_paths(&dirs)
                .filter(|dir| !dir.as_os_str().is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| {
            ["/usr/local/share", "/usr/share"]
                .iter()
                .map(PathBuf::from)
                .collect()
        });
    dirs.extend(system);
    dirs
}

/// Reads `path`'s `.desktop` file into an `Entry`, or none when the file
/// is not one a launcher should show: no `Exec`, a `NoDisplay` or a
/// `Hidden` flag, a `Type` that is not `Application`.
pub(crate) fn read(path: &Path) -> Option<Entry> {
    let source = std::fs::read_to_string(path).ok()?;
    let mut name = None;
    let mut exec = None;
    let mut icon = None;
    let mut summary = None;
    let mut keywords = None;
    let mut terminal = false;
    let mut in_header = true;
    for line in source.lines() {
        // The `Desktop Action` groups after the header hold no keys of
        // ours; only the first group counts.
        if let Some(group) = line.strip_prefix('[') {
            in_header = group.starts_with("Desktop Entry]");
            continue;
        }
        if !in_header {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Name" => name = Some(value.to_owned()),
            "Icon" => icon = Some(value.to_owned()),
            "GenericName" => summary = Some(value.to_owned()),
            // The key's words are one list, `;`-separated.
            "Keywords" => {
                keywords = Some(
                    value
                        .split(';')
                        .map(str::trim)
                        .filter(|w| !w.is_empty())
                        .collect::<Vec<_>>()
                        .join(" "),
                )
            }
            "Exec" => exec = Some(value.to_owned()),
            "Terminal" => terminal = value.eq_ignore_ascii_case("true"),
            "NoDisplay" | "Hidden" if value.eq_ignore_ascii_case("true") => return None,
            "Type" if !value.eq_ignore_ascii_case("Application") => return None,
            _ => {}
        }
    }
    // A launcher's row needs both: what it shows, and what it runs.
    let exec = exec?;
    let name = name.unwrap_or_else(|| fallback_name(path));
    if name.is_empty() {
        return None;
    }
    Some(Entry {
        name,
        exec,
        terminal,
        icon: icon.unwrap_or_default(),
        summary: summary.unwrap_or_default(),
        keywords: keywords.unwrap_or_default(),
    })
}

/// The name a `.desktop` file without one gets: its file's stem, so the
/// row still says something.
fn fallback_name(path: &Path) -> String {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default()
        .replace('-', " ")
}

/// Two entries by name, as the scan keeps them.
fn rank_name(a: &Entry, b: &Entry) -> Ordering {
    a.name
        .to_lowercase()
        .cmp(&b.name.to_lowercase())
        .then_with(|| a.name.cmp(&b.name))
}

/// Runs `entry`: its `Exec` through the shell, field codes dropped (see
/// [`exec_line`]), inside `terminal` when the entry asks for one. The
/// child is left to outlive the launcher: nothing waits for it.
pub(crate) fn run(entry: &Entry, terminal: &str) -> std::io::Result<()> {
    shell(&exec_line(&entry.exec, entry.terminal, terminal))
}

/// Runs `line` through the shell. The child is left to outlive the
/// launcher: nothing waits for it.
pub(crate) fn shell(line: &str) -> std::io::Result<()> {
    let child = process::Command::new("sh")
        .arg("-c")
        .arg(line)
        .stdin(process::Stdio::null())
        .stdout(process::Stdio::null())
        .stderr(process::Stdio::null())
        .spawn()?;
    drop(child);
    Ok(())
}

/// The line the shell runs for `exec`: its field codes (`%f`, `%u` and
/// the rest) dropped — the launcher passes no file — and, when
/// `in_terminal`, prefixed with `terminal` so the program keeps a screen
/// to die in. A `%%` in the file is one `%` here.
fn exec_line(exec: &str, in_terminal: bool, terminal: &str) -> String {
    let mut line = String::with_capacity(exec.len());
    // Field codes sit alone or in runs (`%f %F`); a `%%` is one `%`.
    let mut letters = exec.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '%' => match letters.peek() {
                Some('%') => {
                    letters.next();
                    line.push('%');
                }
                Some(code) if code.is_ascii_alphanumeric() => {
                    letters.next();
                }
                _ => line.push(letter),
            },
            _ => line.push(letter),
        }
    }
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if in_terminal {
        format!("{terminal} {line}")
    } else {
        line
    }
}

/// The applications' source: every entry the scan finds, read again
/// whenever the source opens (one may have been installed since).
pub(crate) struct Apps {
    all: Signal<Vec<Entry>>,
}

impl Apps {
    /// The source, with the applications as they are now.
    pub(crate) fn new() -> Self {
        Self {
            all: signal(scan()),
        }
    }
}

impl Source for Apps {
    fn name(&self) -> &str {
        "apps"
    }

    fn prompt(&self, config: &Config) -> String {
        config.prompt.clone()
    }

    fn rows(&self, query: &str) -> Vec<Row> {
        matching(
            query,
            self.all
                .get()
                .iter()
                .map(|entry| {
                    // A graphical program driven from the shell:
                    // Ctrl+Enter runs it in the configured terminal.
                    let summary = (!entry.summary.is_empty()).then(|| entry.summary.clone());
                    let keywords = format!("{} {}", entry.keywords, entry.summary);
                    let row = Row::new(
                        entry.name.clone(),
                        summary,
                        &keywords,
                        Deed::App(entry.clone()),
                    )
                    .on(
                        Key::ControlEnter,
                        Deed::App(Entry {
                            terminal: true,
                            ..entry.clone()
                        }),
                    );
                    if entry.icon.is_empty() {
                        return row;
                    }
                    row.with_preview(Preview::Icon(entry.icon.clone()))
                })
                .collect(),
        )
    }

    fn opened(&self) {
        self.all.set(scan());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_desktop_file_becomes_an_entry() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("nightowl.desktop");
        std::fs::write(
            &path,
            "[Desktop Entry]\nType=Application\nName=Night Owl\nExec=owl %U\n",
        )
        .unwrap();
        assert_eq!(
            read(&path),
            Some(Entry {
                name: "Night Owl".to_owned(),
                exec: "owl %U".to_owned(),
                terminal: false,
                icon: String::new(),
                summary: String::new(),
                keywords: String::new(),
            })
        );

        let path = dir.path().join("painted.desktop");
        std::fs::write(
            &path,
            "[Desktop Entry]\nType=Application\nName=Painted\nExec=paint\nIcon=painted\n",
        )
        .unwrap();
        assert_eq!(read(&path).unwrap().icon, "painted");
    }

    #[test]
    fn a_file_the_menu_hides_is_not_an_entry() {
        let dir = tempfile::TempDir::new().unwrap();
        let hidden = dir.path().join("hidden.desktop");
        std::fs::write(
            &hidden,
            "[Desktop Entry]\nType=Application\nName=Hush\nExec=hush\nNoDisplay=true\n",
        )
        .unwrap();
        assert_eq!(read(&hidden), None);
        let link = dir.path().join("link.desktop");
        std::fs::write(
            &link,
            "[Desktop Entry]\nType=Link\nName=A place\nURL=https://nsh\n",
        )
        .unwrap();
        assert_eq!(read(&link), None);
        let bare = dir.path().join("bare.desktop");
        std::fs::write(&bare, "[Desktop Entry]\nName=No exec\n").unwrap();
        assert_eq!(read(&bare), None);
    }

    #[test]
    fn an_action_group_does_not_shadow_the_header() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("withactions.desktop");
        std::fs::write(
            &path,
            "[Desktop Entry]\nType=Application\nName=Fine\nExec=fine\n\
             [Desktop Action nope]\nName=Other\nExec=other\nNoDisplay=true\n",
        )
        .unwrap();
        let entry = read(&path).unwrap();
        assert_eq!(entry.name, "Fine");
        assert_eq!(entry.exec, "fine");
    }

    #[test]
    fn a_terminal_entry_is_marked() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("term.desktop");
        std::fs::write(
            &path,
            "[Desktop Entry]\nType=Application\nName=TUI\nExec=tui\nTerminal=true\n",
        )
        .unwrap();
        assert!(read(&path).unwrap().terminal);
    }

    #[test]
    fn an_entry_s_summary_and_keywords_come_along() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("web.desktop");
        std::fs::write(
            &path,
            "[Desktop Entry]\nType=Application\nName=Fox\nExec=fox\n\
             GenericName=Web Browser\nKeywords=web;browser;internet;\n",
        )
        .unwrap();
        let entry = read(&path).unwrap();
        assert_eq!(entry.summary, "Web Browser");
        assert_eq!(entry.keywords, "web browser internet");
        // The empty form stays empty: no row invents a summary.
        let path = dir.path().join("bare2.desktop");
        std::fs::write(
            &path,
            "[Desktop Entry]\nType=Application\nName=Quiet\nExec=quiet\n",
        )
        .unwrap();
        let entry = read(&path).unwrap();
        assert_eq!(entry.summary, "");
        assert_eq!(entry.keywords, "");
    }

    #[test]
    fn field_codes_are_dropped_and_percent_runs() {
        for (exec, expected) in [
            ("owl %U", "owl"),
            ("edit %f -- %F", "edit --"),
            ("echo 100%%", "echo 100%"),
            ("owl", "owl"),
            ("% owl", "% owl"),
        ] {
            assert_eq!(exec_line(exec, false, "kitty"), expected, "{exec}");
        }
        assert_eq!(
            exec_line("tui", true, "kitty"),
            "kitty tui",
            "a terminal entry keeps a screen to die in"
        );
    }
}
