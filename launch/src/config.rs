//! The launcher's configuration: a TypeScript file the user writes
//! (`~/.config/mdrv-launch/config.ts`) with the box's look and habits,
//! the way `~/.config/mdrv-bar/config.ts` is for the bar. nsh's own
//! compiler removes the file's types (nothing is checked) and its
//! QuickJS runs it; `export default { … }` is then read one property at
//! a time, so the file may compute its values and needs no JSON. What
//! the file gets wrong is reported with its line, and the launcher keeps
//! the settings it had.
//!
//! The tongue's bounds: the file may compute its values — a prompt
//! from the hour, a menu built from a table — what it may not do is
//! reach the machine. Bun is a runtime one installs, not an engine
//! one embeds, so it stays outside the daemon, welcome there like nu
//! or python as any other interpreter: a hand's scripting (a
//! wallpaper walker, a device list) stays a script of its own, and
//! the settings only aim it — `list` names the command whose lines
//! fill a menu, `run` the line a choice becomes.
//!
//! An editor walks along: the launcher keeps the settings' TypeScript
//! schema beside the file (`mdrv-launch.d.ts` and a `tsconfig.json`
//! that reads it, rewritten whenever they differ from its own rules),
//! the settings wrapped in `defineConfig` — a global that is nothing
//! at all, seen through here — and `mdrv-launch check` applies the
//! same rules plus the TypeScript's when `tsc` is installed. The
//! launcher itself never reads types: what is refused below is
//! refused here too.
//!
//! ```ts
//! export default defineConfig({
//!   prompt: "run:",            // shown before what is typed
//!   font: "JetBrainsMono Nerd Font, JetBrains Mono, monospace",
//!   font_size: 16,             // points
//!   line_height: 1.5,          // × font_size, one row of the list
//!   width: 460,                // points, the box's width
//!   gap: 14,                   // points from the screen's edges
//!   clearance: 36,             // the bar strip's height, kept clear
//!   corner: "bottom_right",    // bottom_left | top_right | top_left too
//!   max_rows: 6,               // rows of results shown at once
//!   preview: true,             // the held row's preview, in a window
//!                              // of its own above the box
//!   close_after: 5,            // s of no typing or moving before it closes; 0 never
//!   caret: 4,                  // pt between the typing caret and the words
//!                              // it follows; `false` hides the caret
//!   watch: true,               // apply a change of the file while it runs
//!   terminal: "kitty",         // runs entries that ask for a terminal
//!   windows: { prompt: "window:" }, // the window switcher's prompt
//!   menus: {                   // one more source each: `mdrv-launch toggle
//!     wallpaper: {             // wallpaper`, or "/" in the box then its name
//!       prompt: "wall:",
//!       list: "ls-walls",      // a command: `label<TAB>payload<TAB>preview`
//!                              // a line — the third field, a thumbnail,
//!                              // is what the preview shows
//!       preview: true,         // its payload shows as a picture
//!       run: ({ payload }) => `hypr-wp ${payload}`, // the row's words,
//!         quoted whole — or a template, "hypr-wp {payload}", same
//!         meaning; a function is read again at the pick
//!       tab_run: "wl-copy {payload}", // keys beyond Enter: ctrl_run,
//!                                    // shift_run, alt_run, tab_run
//!       keep_open: ["tab"],    // keys that run and leave the box open
//!     },
//!     power: {                 // rows written here; `run` is a shell line
//!                              // and each row may also `ctrl`, `shift`, `alt`, `tab`
//!       rows: [
//!         { label: "Lock", keywords: "lock screen", run: "hyprlock" },
//!         { label: "Exit", run: "hyprctl dispatch exit" },
//!       ],
//!     },
//!     mode: {                  // rows a function computes at each open:
//!       rows: () =>            // the settings may compute, not reach out
//!         new Date().getHours() < 12
//!           ? [{ label: "Morning", run: "wp morning" }]
//!           : [{ label: "Day", run: "wp day" }],
//!     },
//!   },
//!   colors: {
//!     text: "#ffffff",
//!     muted: "#ffffff99",
//!     accent: "#82aaff",     // the row the Up and Down keys hold
//!     shadow: "#000000",     // the text's shadow
//!   },
//!   shadow: { opacity: 1.0, offset: 2.0, blur: 4.0 }, // the text's
//! });
//! ```

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use nsh_core::{Color, element::rgba};
use rquickjs::{CatchResultExt, CaughtError, Context, Module, Runtime, Value};

use crate::{
    menus::{Menu, MenuRows, Run, Written},
    source::Key,
};

/// Which corner of the screen the box tucks into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Corner {
    /// The bottom right corner: the default, out of the way of both the
    /// strip's clock and the middle of the screen.
    #[default]
    BottomRight,
    /// The bottom left corner.
    BottomLeft,
    /// The top right corner.
    TopRight,
    /// The top left corner.
    TopLeft,
}

impl Corner {
    /// Parses `word`, as the settings spell a corner.
    pub(crate) fn parse(word: &str) -> Option<Self> {
        match word.trim().to_ascii_lowercase().as_str() {
            "bottom_right" | "bottom-right" | "bottomright" => Some(Self::BottomRight),
            "bottom_left" | "bottom-left" | "bottomleft" => Some(Self::BottomLeft),
            "top_right" | "top-right" | "topright" => Some(Self::TopRight),
            "top_left" | "top-left" | "topleft" => Some(Self::TopLeft),
            _ => None,
        }
    }

    /// The corner's name, as the settings spell it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::BottomRight => "bottom_right",
            Self::BottomLeft => "bottom_left",
            Self::TopRight => "top_right",
            Self::TopLeft => "top_left",
        }
    }

    /// Whether the corner is one of the screen's right ones: there the
    /// list right-aligns, to hug the edge instead of trailing leftward.
    pub(crate) fn is_right(self) -> bool {
        matches!(self, Self::BottomRight | Self::TopRight)
    }

    /// Whether the corner is one of the screen's low ones: there the
    /// stack hugs the bottom and the keys' first hold sits on the row
    /// nearest the typed line — the list's last.
    pub(crate) fn is_bottom(self) -> bool {
        matches!(self, Self::BottomRight | Self::BottomLeft)
    }
}

/// A color as the settings write it (`#rgb`, `#rgba`, `#rrggbb`,
/// `#rrggbbaa`),
/// parsed once so a wrong one is reported at read time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Swatch {
    /// The color.
    pub(crate) color: Color,
}

impl Swatch {
    /// The color `word` names, when it is one.
    pub(crate) fn parse(word: &str) -> Option<Self> {
        let word = word.trim();
        let hex = word.strip_prefix('#')?;
        if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let number = |from: usize, take: usize| -> Option<u32> {
            u32::from_str_radix(&hex[from..from + take], 16).ok()
        };
        let color = match hex.len() {
            3 => {
                let (r, g, b) = (number(0, 1)?, number(1, 1)?, number(2, 1)?);
                let (r, g, b) = (r << 4 | r, g << 4 | g, b << 4 | b);
                rgba(r << 24 | g << 16 | b << 8 | 0xff)
            }
            4 => {
                let (r, g, b, a) = (number(0, 1)?, number(1, 1)?, number(2, 1)?, number(3, 1)?);
                let (r, g, b, a) = (r << 4 | r, g << 4 | g, b << 4 | b, a << 4 | a);
                rgba(r << 24 | g << 16 | b << 8 | a)
            }
            6 => rgba(number(0, 6)? << 8 | 0xff),
            8 => rgba(number(0, 8)?),
            _ => return None,
        };
        Some(Self {
            color: color.into(),
        })
    }
}

/// The text's shadow: the color is the settings' `colors.shadow`, the
/// rest their `shadow` group. A black blur under white text is what keeps
/// the words readable over any wallpaper.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Shadow {
    /// How dark the shadow is: 0 none, 1 solid.
    pub(crate) opacity: f32,
    /// How far it sits from the glyph, points.
    pub(crate) offset: f32,
    /// How soft its edge is, points.
    pub(crate) blur: f32,
}

impl Default for Shadow {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            offset: 2.0,
            blur: 4.0,
        }
    }
}

/// The window switcher's settings.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Windows {
    /// What is shown before what is typed in the window switcher.
    pub(crate) prompt: String,
}

impl Default for Windows {
    fn default() -> Self {
        Self {
            prompt: "window:".to_owned(),
        }
    }
}

/// The settings, as the file gives them or by default.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Config {
    /// What is shown before what is typed.
    pub(crate) prompt: String,
    /// The typeface, as CSS names families.
    pub(crate) font: String,
    /// The text's size, points.
    pub(crate) font_size: f32,
    /// One row's height, times the text's size.
    pub(crate) line_height: f32,
    /// The box's width, points.
    pub(crate) width: f32,
    /// The box's distance from the screen's edges, points.
    pub(crate) gap: f32,
    /// Points of the screen's bar-side edge kept clear above the gap —
    /// the strip's height, when the launcher shares that edge with it.
    pub(crate) clearance: f32,
    /// The corner the box tucks into.
    pub(crate) corner: Corner,
    /// How many results show at once.
    pub(crate) max_rows: usize,
    /// How long the launcher waits, without a key, before it closes;
    /// 0 stays open until told.
    pub(crate) close_after: f32,
    /// Whether the row the keys hold shows itself in a window of its
    /// own across the corner — a menu row's picture, an entry's or a
    /// window's icon. `false` puts that window away for every source.
    pub(crate) preview: bool,
    /// The directories a menu row's picture may be read from. Read when
    /// the launcher starts (the read grant is taken then), like `watch`.
    pub(crate) preview_roots: Vec<String>,
    /// The typing caret: how many points it stands past the words it
    /// follows; `None` (the file's `caret: false`) hides it.
    pub(crate) caret: Option<f32>,
    /// Whether a change of the file applies while the launcher runs. Read
    /// when the launcher starts; `mdrv-launch reload` applies the file
    /// either way.
    pub(crate) watch: bool,
    /// What runs an entry that asks for a terminal.
    pub(crate) terminal: String,
    /// The window switcher's settings.
    pub(crate) windows: Windows,
    /// The menus the file names, in the order it writes them: a source
    /// each.
    pub(crate) menus: Vec<Menu>,
    /// The text's color.
    pub(crate) text: Swatch,
    /// The color of text that is information (the prompt).
    pub(crate) muted: Swatch,
    /// The color of the row the Up and Down keys hold.
    pub(crate) accent: Swatch,
    /// The text shadow's color.
    pub(crate) shadow_color: Swatch,
    /// The text shadow's shape.
    pub(crate) shadow: Shadow,
}

impl Config {
    /// The settings as a line for the log.
    pub(crate) fn describe(&self) -> String {
        format!(
            "{}, {} pt {} at {}, {} pt from the screen's edge with {} pt of the strip kept \
             clear, the {} corner, {} rows, {}s of quiet, {}, {}, {} menus",
            self.prompt,
            self.font_size,
            self.font,
            self.width,
            self.gap,
            self.clearance,
            self.corner.name(),
            self.max_rows,
            self.close_after,
            match self.caret {
                Some(gap) => format!("a caret {gap} pt from the words"),
                None => "no caret".to_owned(),
            },
            if self.watch {
                "the file watched"
            } else {
                "the file not watched"
            },
            self.menus.len(),
        )
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            prompt: "run:".to_owned(),
            font: "JetBrainsMono Nerd Font, JetBrains Mono, monospace".to_owned(),
            font_size: 16.0,
            line_height: 1.5,
            width: 460.0,
            gap: 14.0,
            clearance: 36.0,
            corner: Corner::BottomRight,
            max_rows: 6,
            close_after: 5.0,
            preview: true,
            preview_roots: Vec::new(),
            caret: Some(4.0),
            watch: true,
            terminal: "kitty".to_owned(),
            windows: Windows::default(),
            menus: Vec::new(),
            text: Swatch::parse("#ffffff").unwrap(),
            muted: Swatch::parse("#ffffff99").unwrap(),
            accent: Swatch::parse("#82aaff").unwrap(),
            shadow_color: Swatch::parse("#000000").unwrap(),
            shadow: Shadow::default(),
        }
    }
}

/// Why a configuration file was not applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Error {
    /// What is wrong, and where: the file and its line when it has one.
    pub(crate) message: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// The launcher's configuration directory.
pub(crate) fn dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .map(|base| base.join("mdrv-launch"))
}

/// The config's file: `config.ts` in the launcher's directory.
pub(crate) fn path() -> Option<PathBuf> {
    Some(dir()?.join("config.ts"))
}

/// The file's settings, the defaults when there is no file.
pub(crate) fn read(path: &Path) -> Result<Config, Error> {
    let source = match std::fs::read_to_string(path) {
        Ok(source) => source,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => {
            return Err(Error {
                message: format!("{}: {e}", path.display()),
            });
        }
    };
    parse(path, &source)
}

/// What the launcher starts with: the settings, and the file to watch
/// (none when the machine has no configuration directory). A file that is
/// wrong is reported, and the defaults apply.
pub(crate) fn load() -> (Config, Option<PathBuf>) {
    let path = path();
    let config = match &path {
        Some(path) => match read(path) {
            Ok(config) => config,
            Err(e) => {
                log::warn!("the configuration stays as it was: {e}");
                Config::default()
            }
        },
        None => Config::default(),
    };
    (config, path)
}

/// Reports the file's settings every time it changes on disk, from a
/// thread, until the process ends.
pub(crate) fn watch(
    path: PathBuf,
    interval: Duration,
    mut changed: impl FnMut(Result<Config, Error>) + Send + 'static,
) {
    let spawned = std::thread::Builder::new()
        .name("mdrv-launch-config".into())
        .spawn(move || {
            let mut last = stamp(&path);
            loop {
                std::thread::sleep(interval);
                let now = stamp(&path);
                if now != last {
                    last = now;
                    changed(read(&path));
                }
            }
        });
    if let Err(e) = spawned {
        log::warn!("the configuration is not watched: {e}");
    }
}

/// Reads the file again, from a thread, and hands the launcher the result
/// through `commands`: the engine thread waits on neither the disk nor
/// the compiler. No file (no configuration directory) only says so.
pub(crate) fn reload(commands: crate::ipc::Commands) {
    let Some(path) = path() else {
        log::warn!("there is no configuration file to reload");
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("mdrv-launch-config".into())
        .spawn(move || {
            let found = read(&path).map(Arc::new).map_err(Arc::new);
            commands.deliver(crate::ipc::Item::Config(found));
        });
    if let Err(e) = spawned {
        log::warn!("the configuration is not reloaded: {e}");
    }
}

/// What changes when the file is written: when, and how long it is.
fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.modified().ok()?, metadata.len()))
}

/// The settings of `source`, a TypeScript module naming itself as
/// `path`'s file does.
fn parse(path: &Path, source: &str) -> Result<Config, Error> {
    run(path, &compile(path, source)?)
}

/// The module the file's source compiles to: nsh's compiler takes the
/// types out.
fn compile(path: &Path, source: &str) -> Result<String, Error> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| {
            matches!(
                Path::new(name).extension().and_then(|e| e.to_str()),
                Some("ts" | "tsx" | "js" | "jsx" | "mjs")
            )
        })
        .unwrap_or("config.ts");
    nsh_bundler::compile_module(name, source, &[]).map_err(|e| Error {
        message: format!("{}: {e}", path.display()),
    })
}

/// Reads `export default` out of the compiled `module`.
fn run(path: &Path, module: &str) -> Result<Config, Error> {
    with_export(path, module, |ctx, root| {
        let say = |message: String| Error {
            message: format!("{}: {message}", path.display()),
        };
        let failed = |e: CaughtError<'_>| say(describe(e));
        let mut config = Config::default();
        for key in root.keys::<String>() {
            let key = key.catch(ctx).map_err(failed)?;
            match key.as_str() {
                "prompt" => config.prompt = word(ctx, root, "prompt")?,
                "font" => config.font = word(ctx, root, "font")?,
                "terminal" => config.terminal = word(ctx, root, "terminal")?,
                "corner" => {
                    let value = word(ctx, root, "corner")?;
                    config.corner = Corner::parse(&value).ok_or_else(|| {
                        say(format!(
                            "`corner` is {value:?}: bottom_right, bottom_left, \
                             top_right or top_left"
                        ))
                    })?;
                }
                "font_size" => config.font_size = number(ctx, root, "font_size")?,
                "line_height" => config.line_height = number(ctx, root, "line_height")?,
                "width" => config.width = number(ctx, root, "width")?,
                "gap" => config.gap = number(ctx, root, "gap")?,
                "clearance" => config.clearance = number(ctx, root, "clearance")?,
                "close_after" => config.close_after = number(ctx, root, "close_after")?,
                "caret" => {
                    let value: Value = root.get("caret").catch(ctx).map_err(failed)?;
                    config.caret = match value.type_of() {
                        rquickjs::Type::Bool => {
                            let on: bool = root.get("caret").catch(ctx).map_err(failed)?;
                            if on {
                                return Err(say(
                                    "`caret` is true: a number of points, or false".to_owned()
                                ));
                            }
                            None
                        }
                        rquickjs::Type::Int | rquickjs::Type::Float => {
                            let gap = number(ctx, root, "caret")?;
                            if gap < 0.0 {
                                return Err(say(format!("`caret` is {gap}: not below 0")));
                            }
                            Some(gap)
                        }
                        _ => {
                            return Err(say(
                                "`caret` is not a number of points or false".to_owned()
                            ));
                        }
                    };
                }
                "max_rows" => {
                    let value: Option<f64> = root.get("max_rows").catch(ctx).map_err(failed)?;
                    let rows = value.ok_or_else(|| say("`max_rows` is missing".to_owned()))?;
                    config.max_rows = usize::try_from(rows.round() as i64)
                        .map_err(|_| say(format!("`max_rows` is {rows}: not a count of rows")))?;
                }
                "watch" => {
                    let watch: Option<bool> = root.get("watch").catch(ctx).map_err(failed)?;
                    config.watch = watch.ok_or_else(|| say("`watch` is missing".to_owned()))?;
                }
                "preview" => {
                    let preview: Option<bool> = root.get("preview").catch(ctx).map_err(failed)?;
                    config.preview =
                        preview.ok_or_else(|| say("`preview` is missing".to_owned()))?;
                }
                "preview_roots" => {
                    let value: Value = root.get("preview_roots").catch(ctx).map_err(failed)?;
                    let array = value.as_array().ok_or_else(|| {
                        say("`preview_roots` is not a list of directories".to_owned())
                    })?;
                    let mut roots = Vec::new();
                    for (nth, value) in array.iter::<Value>().enumerate() {
                        let value = value.catch(ctx).map_err(failed)?;
                        let path: Option<String> = value.get().ok();
                        roots.push(path.filter(|path| !path.trim().is_empty()).ok_or_else(
                            || say(format!("`preview_roots[{nth}]` is not a directory")),
                        )?);
                    }
                    config.preview_roots = roots;
                }
                "windows" => {
                    let value: Value = root.get("windows").catch(ctx).map_err(failed)?;
                    let value = value
                        .as_object()
                        .ok_or_else(|| say("`windows` is not an object".to_owned()))?;
                    for key in value.keys::<String>() {
                        let key = key.catch(ctx).map_err(failed)?;
                        match key.as_str() {
                            "prompt" => {
                                config.windows.prompt =
                                    a_word(ctx, value, "prompt", "windows.prompt", &say)?
                            }
                            other => {
                                return Err(say(format!(
                                    "`windows.{other}` is not a setting (prompt)"
                                )));
                            }
                        }
                    }
                }
                "menus" => config.menus = menus(ctx, root, &say)?,
                "colors" => {
                    let value: Value = root.get("colors").catch(ctx).map_err(failed)?;
                    let value = value
                        .as_object()
                        .ok_or_else(|| say("`colors` is not an object".to_owned()))?;
                    for key in value.keys::<String>() {
                        let key = key.catch(ctx).map_err(failed)?;
                        match key.as_str() {
                            "text" => config.text = swatch(ctx, value, "text")?,
                            "muted" => config.muted = swatch(ctx, value, "muted")?,
                            "accent" => config.accent = swatch(ctx, value, "accent")?,
                            "shadow" => config.shadow_color = swatch(ctx, value, "shadow")?,
                            _ => {
                                return Err(say(format!(
                                    "`colors.{key}` is not a setting (text, muted, \
                                     accent, shadow)"
                                )));
                            }
                        }
                    }
                }
                "shadow" => {
                    let value: Value = root.get("shadow").catch(ctx).map_err(failed)?;
                    let value = value
                        .as_object()
                        .ok_or_else(|| say("`shadow` is not an object".to_owned()))?;
                    for key in value.keys::<String>() {
                        let key = key.catch(ctx).map_err(failed)?;
                        let number = number(ctx, value, &key)?;
                        match key.as_str() {
                            "opacity" => {
                                if !(0.0..=1.0).contains(&number) {
                                    return Err(say(format!(
                                        "`shadow.opacity` is {number}: between 0 and 1"
                                    )));
                                }
                                config.shadow.opacity = number;
                            }
                            "offset" => config.shadow.offset = number,
                            "blur" => config.shadow.blur = number,
                            _ => {
                                return Err(say(format!(
                                    "`shadow.{key}` is not a setting (opacity, offset, blur)"
                                )));
                            }
                        }
                    }
                }
                other => {
                    return Err(say(format!(
                        "`{other}` is not a setting (prompt, font, font_size, line_height, \
                         width, gap, clearance, corner, max_rows, close_after, caret, \
                         watch, preview, preview_roots, terminal, \
                         windows, menus, colors, shadow)"
                    )));
                }
            }
        }
        Ok(config)
    })
}

/// The rows the menu `name`'s `rows` function computes: the file is read
/// and run again at every call, the way a menu's `list` command is run
/// again. A menu whose `rows` were written in the file is answered by
/// [`read`], not here.
pub(crate) fn call_rows(path: &Path, name: &str) -> Result<Vec<Written>, Error> {
    let source = std::fs::read_to_string(path).map_err(|e| Error {
        message: format!("{}: {e}", path.display()),
    })?;
    run_rows(path, &compile(path, &source)?, name)
}

/// [`call_rows`] of an already compiled `module`.
fn run_rows(path: &Path, module: &str, name: &str) -> Result<Vec<Written>, Error> {
    let say = |message: String| Error {
        message: format!("{}: {message}", path.display()),
    };
    with_export(path, module, |ctx, root| rows_of(ctx, root, name, &say))
}

/// The `export default` of the compiled `module`, its top-level code run
/// to the end, handed to `read`.
fn with_export<T, F>(path: &Path, module: &str, read: F) -> Result<T, Error>
where
    F: for<'js> FnOnce(&rquickjs::Ctx<'js>, &rquickjs::Object<'js>) -> Result<T, Error>,
{
    let say = |message: String| Error {
        message: format!("{}: {message}", path.display()),
    };
    let runtime = Runtime::new().map_err(|e| say(format!("QuickJS: {e}")))?;
    let context = Context::full(&runtime).map_err(|e| say(format!("QuickJS: {e}")))?;
    context.with(|ctx| {
        let failed = |e: CaughtError<'_>| say(describe(e));
        // The settings may wrap themselves in `defineConfig`, the
        // wrapper an editor's types know: a global of nothing, the
        // value seen through.
        ctx.eval::<(), _>("globalThis.defineConfig = (config) => config")
            .map_err(|e| say(format!("{e}")))?;
        let (evaluated, promise) = Module::declare(ctx.clone(), "config.js", module)
            .catch(&ctx)
            .map_err(failed)?
            .eval()
            .catch(&ctx)
            .map_err(failed)?;
        // A module's own top-level code runs on the job queue: drain it so
        // the module has really run; a throw in it reaches us here as the
        // promise's rejection, and `catch` turns that into our error.
        while ctx.execute_pending_job() {}
        if let Some(result) = promise.result::<Value>() {
            result.catch(&ctx).map_err(failed)?;
        }
        let namespace = evaluated.namespace().catch(&ctx).map_err(failed)?;
        let root: Value = namespace.get("default").catch(&ctx).map_err(failed)?;
        let root = root
            .as_object()
            .ok_or_else(|| say("`export default` is not an object".to_owned()))?;
        read(&ctx, root)
    })
}

/// The one alternate `run` a test compares, if the menu carries one.
#[cfg(test)]
fn menu_alt(menu: &Menu) -> Option<(Key, Run)> {
    let (key, run) = menu.alt_runs.first()?;
    Some((*key, run.clone()))
}

/// What one `run` of a menu is: the word a template stands in, or the
/// function the pick calls with the row's words.
fn run_of<'js>(value: &Value<'js>, key: &str, say: &dyn Fn(String) -> Error) -> Result<Run, Error> {
    if value.as_function().is_some() {
        return Ok(Run::Computed);
    }
    let line: Option<String> = value.get().ok().flatten();
    let line = line.filter(|line| !line.trim().is_empty()).ok_or_else(|| {
        say(format!(
            "`{key}` is the line a listed row runs, or a function of the row's words"
        ))
    })?;
    Ok(Run::Template(line))
}

/// The line the menu `name`'s `run` function makes for a listed row's
/// words: the file is read again — the function answers with what the
/// settings say now — and called with `label`, `payload` and `shown`,
/// each quoted whole as the shell needs. `shown` is the row's third
/// field, or the payload's when it names none.
pub(crate) fn call_run(
    menu: &str,
    label: &str,
    payload: &str,
    shown: Option<&str>,
) -> Result<String, Error> {
    let path = path().ok_or_else(|| Error {
        message: "the settings' directory is not known".to_owned(),
    })?;
    let source = std::fs::read_to_string(&path).map_err(|e| Error {
        message: format!("{}: {e}", path.display()),
    })?;
    let module = compile(&path, &source)?;
    let say = |message: String| Error {
        message: format!("{}: {message}", path.display()),
    };
    with_export(&path, &module, |ctx, root| {
        run_line(ctx, root, menu, label, payload, shown, &say)
    })
}

/// The menu `name`'s `run` function, called with the row's words: what
/// it returns is the line the shell runs. The row's words each arrive
/// quoted whole, and an answer that is not a line is refused.
#[allow(clippy::too_many_arguments)]
fn run_line<'js>(
    ctx: &rquickjs::Ctx<'js>,
    root: &rquickjs::Object<'js>,
    name: &str,
    label: &str,
    payload: &str,
    shown: Option<&str>,
    say: &dyn Fn(String) -> Error,
) -> Result<String, Error> {
    let menus: Value = root.get("menus").catch(ctx).map_err(|e| say(describe(e)))?;
    let menus = menus
        .as_object()
        .ok_or_else(|| say("`menus` is not an object of menus".to_owned()))?;
    let menu: Value = menus.get(name).catch(ctx).map_err(|e| say(describe(e)))?;
    let menu = menu
        .as_object()
        .ok_or_else(|| say(format!("`menus.{name}` is not an object")))?;
    let run: Value = menu.get("run").catch(ctx).map_err(|e| say(describe(e)))?;
    let function = run.as_function().ok_or_else(|| {
        say(format!(
            "`menus.{name}.run` is not a function at the pick: the settings changed shape"
        ))
    })?;
    let row = rquickjs::Object::new(ctx.clone()).map_err(|e| say(format!("{e}")))?;
    row.set("label", crate::menus::quoted(label))
        .map_err(|e| say(format!("{e}")))?;
    row.set("payload", crate::menus::quoted(payload))
        .map_err(|e| say(format!("{e}")))?;
    row.set("shown", crate::menus::quoted(shown.unwrap_or(payload)))
        .map_err(|e| say(format!("{e}")))?;
    let answer: Value = function
        .call((row,))
        .catch(ctx)
        .map_err(|e| say(format!("`menus.{name}.run` said: {}", describe(e))))?;
    let line: String = answer
        .get()
        .map_err(|_| say(format!("`menus.{name}.run` is not a line for the shell")))?;
    if line.trim().is_empty() {
        return Err(say(format!("`menus.{name}.run` is empty: no line to run")));
    }
    Ok(line)
}

/// The rows the menu `name`'s `rows` function computes: the function is
/// called with nothing, and its array is read as rows.
fn rows_of<'js>(
    ctx: &rquickjs::Ctx<'js>,
    root: &rquickjs::Object<'js>,
    name: &str,
    say: &dyn Fn(String) -> Error,
) -> Result<Vec<Written>, Error> {
    let menus: Value = root.get("menus").catch(ctx).map_err(|e| say(describe(e)))?;
    let menus = menus
        .as_object()
        .ok_or_else(|| say("`menus` is not an object of menus".to_owned()))?;
    let menu: Value = menus.get(name).catch(ctx).map_err(|e| say(describe(e)))?;
    let menu = menu
        .as_object()
        .ok_or_else(|| say(format!("`menus.{name}` is not an object")))?;
    let rows: Value = menu.get("rows").catch(ctx).map_err(|e| say(describe(e)))?;
    let function = rows
        .as_function()
        .ok_or_else(|| say(format!("`menus.{name}.rows` is not a function")))?;
    let returned: Value = function.call(()).catch(ctx).map_err(|e| say(describe(e)))?;
    let array = returned
        .as_array()
        .ok_or_else(|| say(format!("`menus.{name}.rows` is not an array of rows")))?;
    let mut found = Vec::new();
    for (nth, value) in array.iter::<Value>().enumerate() {
        let value = value.catch(ctx).map_err(|e| say(describe(e)))?;
        found.push(a_written(
            ctx,
            value,
            &format!("menus.{name}.rows[{nth}]"),
            say,
        )?);
    }
    Ok(found)
}

/// The word `object`'s `name` names, or the error that it is missing or
/// is not a word.
fn word<'js>(ctx: &rquickjs::Ctx<'js>, object: &Value<'js>, name: &str) -> Result<String, Error> {
    let failed = |e: CaughtError<'js>| Error {
        message: describe(e),
    };
    let object = object.as_object().ok_or_else(|| Error {
        message: format!("`{name}`'s home is not an object"),
    })?;
    let value: Option<Value> = object.get(name).catch(ctx).map_err(failed)?;
    let value = value.ok_or_else(|| Error {
        message: format!("`{name}` is missing"),
    })?;
    let word: Option<String> = value.get().ok();
    word.ok_or_else(|| Error {
        message: format!("`{name}` is not a word"),
    })
}

/// The number `object`'s `name` names, or the error that it is missing or
/// is not a number.
fn number<'js>(ctx: &rquickjs::Ctx<'js>, object: &Value<'js>, name: &str) -> Result<f32, Error> {
    let failed = |e: CaughtError<'js>| Error {
        message: describe(e),
    };
    let object = object.as_object().ok_or_else(|| Error {
        message: format!("`{name}`'s home is not an object"),
    })?;
    let value: Option<f64> = object.get(name).catch(ctx).map_err(failed)?;
    let number = value.ok_or_else(|| Error {
        message: format!("`{name}` is missing"),
    })?;
    if !number.is_finite() {
        return Err(Error {
            message: format!("`{name}` is {number}: not a finite number"),
        });
    }
    Ok(number as f32)
}

/// The swatch `object`'s `name` names, or the error that it is missing,
/// is not a word, or is not a color the settings can read.
fn swatch<'js>(ctx: &rquickjs::Ctx<'js>, object: &Value<'js>, name: &str) -> Result<Swatch, Error> {
    let word = word(ctx, object, name)?;
    Swatch::parse(&word).ok_or_else(|| Error {
        message: format!("`colors.{name}` is {word:?}: #rgb, #rgba, #rrggbb or #rrggbbaa"),
    })
}

/// The `menus` setting: every menu the file names, in its order. A menu's
/// name is the word the socket and the switcher know it by.
fn menus<'js>(
    ctx: &rquickjs::Ctx<'js>,
    root: &rquickjs::Object<'js>,
    say: &dyn Fn(String) -> Error,
) -> Result<Vec<Menu>, Error> {
    let value: Value = root.get("menus").catch(ctx).map_err(|e| say(describe(e)))?;
    if value.is_array() {
        return Err(say("`menus` is an object of menus, by name".to_owned()));
    }
    let menus = value
        .as_object()
        .ok_or_else(|| say("`menus` is not an object of menus".to_owned()))?;
    let mut found = Vec::new();
    for name in menus.keys::<String>() {
        let name = name.catch(ctx).map_err(|e| say(describe(e)))?;
        if !a_source_word(&name) {
            return Err(say(format!(
                "a menu is named {name:?}: lowercase letters, digits, `-` and `_`, \
                 24 at most"
            )));
        }
        if matches!(name.as_str(), "apps" | "windows" | "dmenu") {
            return Err(say(format!(
                "a menu is named `{name}`: the launcher's own sources keep that name"
            )));
        }
        let value: Value = menus
            .get(name.as_str())
            .catch(ctx)
            .map_err(|e| say(describe(e)))?;
        found.push(menu(ctx, &value, &name, say)?);
    }
    Ok(found)
}

/// Whether `name` is a word a source can be named by.
fn a_source_word(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 24
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// The menu `value` is, named `name` by the file.
fn menu<'js>(
    ctx: &rquickjs::Ctx<'js>,
    value: &Value<'js>,
    name: &str,
    say: &dyn Fn(String) -> Error,
) -> Result<Menu, Error> {
    let object = value
        .as_object()
        .ok_or_else(|| say(format!("`menus.{name}` is not an object")))?;
    let mut menu = Menu {
        name: name.to_owned(),
        prompt: None,
        rows: MenuRows::Written(Vec::new()),
        list: None,
        run: None,
        alt_runs: Vec::new(),
        keep_open: Vec::new(),
        preview: false,
    };
    for setting in object.keys::<String>() {
        let setting = setting.catch(ctx).map_err(|e| say(describe(e)))?;
        match setting.as_str() {
            "prompt" => {
                menu.prompt = Some(a_word(
                    ctx,
                    object,
                    "prompt",
                    &format!("menus.{name}.prompt"),
                    say,
                )?)
            }
            "preview" => {
                let preview: Option<bool> = object
                    .get("preview")
                    .catch(ctx)
                    .map_err(|e| say(describe(e)))?;
                menu.preview =
                    preview.ok_or_else(|| say(format!("`menus.{name}.preview` is missing")))?;
            }
            "rows" => menu.rows = menu_rows(ctx, object, name, say)?,
            "list" => {
                menu.list = Some(a_word(
                    ctx,
                    object,
                    "list",
                    &format!("menus.{name}.list"),
                    say,
                )?)
            }
            "run" => {
                let value: Option<Value<'js>> =
                    object.get("run").catch(ctx).map_err(|e| say(describe(e)))?;
                if let Some(value) = value {
                    let what = run_of(&value, &format!("menus.{name}.run"), say)?;
                    menu.run = Some(what);
                }
            }
            "ctrl_run" | "shift_run" | "alt_run" | "tab_run" => {
                let value: Option<Value<'js>> = object
                    .get(&setting)
                    .catch(ctx)
                    .map_err(|e| say(describe(e)))?;
                if let Some(value) = value {
                    let what = run_of(&value, &format!("menus.{name}.{setting}"), say)?;
                    let key = match setting.as_str() {
                        "ctrl_run" => Key::ControlEnter,
                        "shift_run" => Key::ShiftEnter,
                        "alt_run" => Key::AltEnter,
                        _ => Key::Tab,
                    };
                    menu.alt_runs.push((key, what));
                }
            }
            "keep_open" => menu.keep_open = a_keys(ctx, object, name, say)?,
            other => {
                return Err(say(format!(
                    "`menus.{name}.{other}` is not a setting (prompt, preview, rows, \
                     list, run, ctrl_run, shift_run, alt_run, tab_run, keep_open)"
                )));
            }
        }
    }
    let key = format!("menus.{name}");
    match (&menu.rows, &menu.list, &menu.run) {
        (_, None, None) if !menu.alt_runs.is_empty() => {
            let alt = alt_run_name(menu.alt_runs[0].0);
            return Err(say(format!(
                "`{key}.{alt}` is the line a listed row runs: `rows` carry their own"
            )));
        }
        (MenuRows::Written(rows), None, None) if !rows.is_empty() => {}
        (MenuRows::Computed, None, None) => {}
        (MenuRows::Written(rows), list, _run) if !rows.is_empty() && list.is_some() => {
            return Err(say(format!(
                "`{key}` has `rows` and `list`: one of the two"
            )));
        }
        (MenuRows::Computed, Some(_), _) => {
            return Err(say(format!(
                "`{key}` has `rows` and `list`: one of the two"
            )));
        }
        (MenuRows::Written(rows), Some(_), run @ Some(_)) if rows.is_empty() => {
            // Only a template can misspell a placeholder; a function
            // is called at the pick, and its faults are said there.
            if let Some(Run::Template(run)) = run
                && let Some(unclosed) = unclosed(run)
            {
                return Err(say(format!(
                    "`{key}.run` has `{unclosed}` that no brace closes: the placeholders are {{label}} and {{payload}}"
                )));
            }
        }
        (_, _, Some(_)) => {
            return Err(say(format!(
                "`{key}.run` is the line a listed row runs: `rows` carry their own"
            )));
        }
        (_, Some(_), None) => {
            return Err(say(format!(
                "`{key}.run` is missing: a listed row needs the line it runs"
            )));
        }
        _ => {
            return Err(say(format!(
                "`{key}` lists nothing: `rows` written, a `rows` function, or `list` with `run`"
            )));
        }
    }
    Ok(menu)
}

/// The settings' word for the key, in the errors and the header.
fn alt_run_name(key: Key) -> &'static str {
    match key {
        Key::ControlEnter => "ctrl_run",
        Key::ShiftEnter => "shift_run",
        Key::AltEnter => "alt_run",
        Key::Tab => "tab_run",
        Key::Enter => "run",
    }
}

/// The keys a menu's `keep_open` names, or none.
fn a_keys<'js>(
    ctx: &rquickjs::Ctx<'js>,
    object: &rquickjs::Object<'js>,
    name: &str,
    say: &dyn Fn(String) -> Error,
) -> Result<Vec<Key>, Error> {
    let value: Option<Value<'js>> = object
        .get("keep_open")
        .catch(ctx)
        .map_err(|e| say(describe(e)))?;
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let array = value
        .as_array()
        .ok_or_else(|| say(format!("`menus.{name}.keep_open` is not a list of keys")))?;
    let mut keys = Vec::new();
    for nth in 0..array.len() {
        let value = array.get::<Value>(nth).map_err(|e| say(format!("{e}")))?;
        let word: String = value
            .get()
            .map_err(|_| say(format!("`menus.{name}.keep_open[{nth}]` is not a word")))?;
        let key = match word.trim() {
            "enter" => Key::Enter,
            "ctrl" => Key::ControlEnter,
            "shift" => Key::ShiftEnter,
            "alt" => Key::AltEnter,
            "tab" => Key::Tab,
            _ => {
                return Err(say(format!(
                    "`menus.{name}.keep_open[{nth}]` is not a key (enter, ctrl, shift, alt, tab)"
                )));
            }
        };
        keys.push(key);
    }
    Ok(keys)
}

/// What the `rows` of the menu `name` is: rows written in the file, or
/// a function of them the box asks at every open.
fn menu_rows<'js>(
    ctx: &rquickjs::Ctx<'js>,
    object: &rquickjs::Object<'js>,
    name: &str,
    say: &dyn Fn(String) -> Error,
) -> Result<MenuRows, Error> {
    let value: Value = object
        .get("rows")
        .catch(ctx)
        .map_err(|e| say(describe(e)))?;
    if value.as_function().is_some() {
        return Ok(MenuRows::Computed);
    }
    if value.as_array().is_some() {
        return Ok(MenuRows::Written(written(ctx, value, name, say)?));
    }
    Err(say(format!(
        "`menus.{name}.rows` is not an array of rows, or a function making them"
    )))
}

/// The rows written in the `rows` array of the menu `name`.
fn written<'js>(
    ctx: &rquickjs::Ctx<'js>,
    value: Value<'js>,
    name: &str,
    say: &dyn Fn(String) -> Error,
) -> Result<Vec<Written>, Error> {
    let array = value
        .as_array()
        .ok_or_else(|| say(format!("`menus.{name}.rows` is not an array of rows")))?;
    let mut found = Vec::new();
    for (nth, value) in array.iter::<Value>().enumerate() {
        let value = value.catch(ctx).map_err(|e| say(describe(e)))?;
        found.push(a_written(
            ctx,
            value,
            &format!("menus.{name}.rows[{nth}]"),
            say,
        )?);
    }
    Ok(found)
}

/// The row the row-object `value` is, spelled `key` in errors: a label,
/// the line picking it runs, and keywords to match by.
fn a_written<'js>(
    ctx: &rquickjs::Ctx<'js>,
    value: Value<'js>,
    key: &str,
    say: &dyn Fn(String) -> Error,
) -> Result<Written, Error> {
    let row = value
        .as_object()
        .ok_or_else(|| say(format!("`{key}` is not an object")))?;
    let mut written = Written {
        label: String::new(),
        keywords: String::new(),
        run: String::new(),
        alternates: Vec::new(),
    };
    for setting in row.keys::<String>() {
        let setting = setting.catch(ctx).map_err(|e| say(describe(e)))?;
        match setting.as_str() {
            "label" => written.label = a_word(ctx, row, "label", &format!("{key}.label"), say)?,
            "keywords" => {
                written.keywords = a_word(ctx, row, "keywords", &format!("{key}.keywords"), say)?
            }
            "run" => written.run = a_word(ctx, row, "run", &format!("{key}.run"), say)?,
            "ctrl" | "shift" | "alt" | "tab" => {
                let value: Option<Value<'js>> =
                    row.get(&setting).catch(ctx).map_err(|e| say(describe(e)))?;
                if let Some(value) = value {
                    let line = value
                        .get::<Option<String>>()
                        .ok()
                        .flatten()
                        .filter(|line| !line.trim().is_empty())
                        .ok_or_else(|| say(format!("`{key}.{setting}` is not a word")))?;
                    let at = match setting.as_str() {
                        "ctrl" => Key::ControlEnter,
                        "shift" => Key::ShiftEnter,
                        "alt" => Key::AltEnter,
                        _ => Key::Tab,
                    };
                    written.alternates.push((at, line));
                }
            }
            other => {
                return Err(say(format!(
                    "`{key}.{other}` is not a setting (label, keywords, run, ctrl, shift, \
                     alt, tab)"
                )));
            }
        }
    }
    if written.label.is_empty() {
        return Err(say(format!("`{key}.label` is missing")));
    }
    if written.run.is_empty() {
        return Err(say(format!(
            "`{key}.run` is missing: a row needs the line it runs"
        )));
    }
    Ok(written)
}

/// A placeholder in `run` that no `}` closes, if there is one.
fn unclosed(run: &str) -> Option<&'static str> {
    ["{label", "{payload"].into_iter().find(|marker| {
        run.match_indices(marker)
            .any(|(at, _)| !run[at + marker.len()..].starts_with('}'))
    })
}

/// The word `object`'s `property` is, under the setting spelled `key` in
/// errors: the error that it is missing or is not a word.
fn a_word<'js>(
    ctx: &rquickjs::Ctx<'js>,
    object: &rquickjs::Object<'js>,
    property: &str,
    key: &str,
    say: &dyn Fn(String) -> Error,
) -> Result<String, Error> {
    let value: Option<Value<'js>> = object
        .get(property)
        .catch(ctx)
        .map_err(|e| say(describe(e)))?;
    let value = value.ok_or_else(|| say(format!("`{key}` is missing")))?;
    let word: Option<String> = value.get().ok();
    word.filter(|word| !word.trim().is_empty())
        .ok_or_else(|| say(format!("`{key}` is not a word")))
}

/// A script that failed, as its exception says it.
fn describe(error: CaughtError<'_>) -> String {
    match error {
        CaughtError::Exception(exception) => exception.to_string(),
        CaughtError::Value(value) => value
            .get::<String>()
            .unwrap_or_else(|_| "a value was thrown".to_owned()),
        CaughtError::Error(error) => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(source: &str) -> Result<Config, Error> {
        super::parse(Path::new("config.ts"), source)
    }

    #[test]
    fn no_file_is_the_defaults() {
        let config = Config::default();
        assert_eq!(config.prompt, "run:");
        assert_eq!(config.corner, Corner::BottomRight);
        assert_eq!(config.max_rows, 6);
        assert_eq!(config.close_after, 5.0);
        assert_eq!(config.caret, Some(4.0));
        assert!(config.watch);
    }

    #[test]
    fn a_file_names_its_settings() {
        let config = parse(
            "export default { prompt: 'run ', corner: 'top_left', font_size: 20, \
             max_rows: 3, close_after: 0, watch: false, terminal: 'foot', \
             colors: { text: '#fff' }, \
             shadow: { blur: 0, offset: 2, opacity: 0.5 } }",
        )
        .unwrap();
        assert_eq!(config.prompt, "run ");
        assert_eq!(config.corner, Corner::TopLeft);
        assert_eq!(config.font_size, 20.0);
        assert_eq!(config.max_rows, 3);
        assert_eq!(config.close_after, 0.0);
        assert_eq!(config.caret, Some(4.0));
        assert!(!config.watch);
        assert_eq!(config.terminal, "foot");
        assert_eq!(config.shadow.blur, 0.0);
        assert_eq!(config.shadow.offset, 2.0);
        assert_eq!(config.shadow.opacity, 0.5);
    }

    #[test]
    fn the_caret_is_a_gap_or_is_gone() {
        let config = parse("export default { caret: 8 }").unwrap();
        assert_eq!(config.caret, Some(8.0));
        let config = parse("export default { caret: false }").unwrap();
        assert_eq!(config.caret, None);
        assert!(parse("export default { caret: true }").is_err());
        assert!(parse("export default { caret: -1 }").is_err());
        assert!(parse("export default { caret: 'wide' }").is_err());
    }

    #[test]
    fn a_wrong_word_is_the_error_with_the_key() {
        let e = parse("export default { corner: 'middle' }").unwrap_err();
        assert!(e.message.contains("`corner` is \"middle\""), "{e}");
        let e = parse("export default { colors: { text: 'white' } }").unwrap_err();
        assert!(e.message.contains("`colors.text`"), "{e}");
        let e = parse("export default { nope: 1 }").unwrap_err();
        assert!(e.message.contains("`nope` is not a setting"), "{e}");
    }

    #[test]
    fn a_swatch_reads_hex_of_three_six_and_eight() {
        let white = Swatch::parse("#ffffff").unwrap().color;
        let white8 = Swatch::parse("#ffffff66").unwrap().color;
        let short = Swatch::parse("#fff").unwrap().color;
        assert_ne!(white, white8, "the last pair is the alpha");
        assert_eq!(short, white, "#fff expands each digit");
        assert_eq!(Swatch::parse("ffffff"), None);
        assert_eq!(Swatch::parse("#fffff"), None);
    }

    #[test]
    fn a_file_names_its_menus() {
        let config = parse(
            "export default { windows: { prompt: 'go:' }, menus: { \
               power: { rows: [ \
                 { label: 'Lock', keywords: 'lock screen', run: 'hyprlock' }, \
                 { label: 'Exit', run: 'hyprctl dispatch exit' } ] }, \
               wallpaper: { list: 'ls-walls', run: 'hypr-wp {payload} -p' }, \
               notes: { prompt: 'note:', list: 'ls', run: 'x {label}' } } }",
        )
        .unwrap();
        assert_eq!(config.windows.prompt, "go:");
        let names: Vec<&str> = config.menus.iter().map(|menu| menu.name.as_str()).collect();
        assert_eq!(
            names,
            ["power", "wallpaper", "notes"],
            "in the file's order"
        );
        let power = &config.menus[0];
        assert_eq!(power.prompt(), "power:", "a menu without a prompt is named");
        let MenuRows::Written(rows) = &power.rows else {
            panic!("the power menu's rows were written");
        };
        assert_eq!(rows[0].keywords, "lock screen");
        assert_eq!(rows[1].run, "hyprctl dispatch exit");
        let wallpaper = &config.menus[1];
        assert_eq!(
            (
                wallpaper.list.as_deref(),
                wallpaper.run.as_ref(),
                menu_alt(&config.menus[1]),
            ),
            (
                Some("ls-walls"),
                Some(&Run::Template("hypr-wp {payload} -p".to_owned())),
                None,
            )
        );
        assert!(matches!(wallpaper.rows, MenuRows::Written(ref rows) if rows.is_empty()));
        assert_eq!(config.menus[2].prompt(), "note:");
        assert_eq!(Config::default().windows.prompt, "window:");
        assert!(Config::default().menus.is_empty());
    }

    #[test]
    fn a_menu_that_cannot_work_is_the_error() {
        for (source, expected) in [
            (
                "export default { menus: [] }",
                "`menus` is an object of menus",
            ),
            (
                "export default { menus: { Wallpaper: {} } }",
                "a menu is named \"Wallpaper\"",
            ),
            (
                "export default { menus: { apps: { list: 'l', run: 'r' } } }",
                "keep that name",
            ),
            (
                "export default { menus: { w: {} } }",
                "`menus.w` lists nothing",
            ),
            (
                "export default { menus: { w: { list: 'l' } } }",
                "`menus.w.run` is missing",
            ),
            (
                "export default { menus: { w: { rows: [{ label: 'a', run: 'b' }], list: 'l' } } }",
                "has `rows` and `list`",
            ),
            (
                "export default { menus: { w: { rows: [{ label: 'a', run: 'b' }], run: 'x' } } }",
                "`menus.w.run` is the line a listed row runs",
            ),
            (
                "export default { menus: { w: { list: 'l', run: 'x {payload' } } }",
                "has `{payload` that no brace closes",
            ),
            (
                "export default { menus: { w: { list: 'l', run: 'x', tip: 1 } } }",
                "`menus.w.tip` is not a setting (prompt, preview, rows, list, run, \
                     ctrl_run, shift_run, alt_run, tab_run, keep_open)",
            ),
            (
                "export default { menus: { w: { rows: [{ label: 'a' }] } } }",
                "`menus.w.rows[0].run` is missing",
            ),
            (
                "export default { menus: { w: { rows: [{ run: 'x', nope: 1 }] } } }",
                "`menus.w.rows[0].nope` is not a setting (label, keywords, run, ctrl, shift, alt, tab)",
            ),
            (
                "export default { menus: { w: { rows: [{ label: ' ', run: 'x' }] } } }",
                "`menus.w.rows[0].label` is not a word",
            ),
            (
                "export default { windows: { prompt: 4 } }",
                "`windows.prompt` is not a word",
            ),
            (
                "export default { windows: { rows: 4 } }",
                "`windows.rows` is not a setting (prompt)",
            ),
        ] {
            let e = parse(source).unwrap_err();
            assert!(e.message.contains(expected), "{source}: {e}");
        }
    }

    #[test]
    fn corners_parse_by_any_spelling() {
        assert_eq!(Corner::parse("bottom-right"), Some(Corner::BottomRight));
        assert_eq!(Corner::parse(" TopLeft "), Some(Corner::TopLeft));
        assert_eq!(Corner::parse("center"), None);
    }

    /// [`call_rows`] of a source, no file written: the module is
    /// compiled and run as the box would run it.
    fn rows_of_source(source: &str, name: &str) -> Result<Vec<Written>, Error> {
        let module = nsh_bundler::compile_module("config.ts", source, &[]).map_err(|e| Error {
            message: format!("config.ts: {e}"),
        })?;
        run_rows(Path::new("config.ts"), &module, name)
    }

    #[test]
    fn a_rows_function_makes_a_computed_menu() {
        let source = "export default { menus: { mode: { rows: () => \
            [{ label: \"L\", keywords: \"k\", run: \"r\" }] } } }";
        let config = parse(source).unwrap();
        let menu = config.menus.last().unwrap();
        assert!(matches!(menu.rows, MenuRows::Computed));
        let rows = rows_of_source(source, "mode").unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].label, "L");
        assert_eq!(rows[0].keywords, "k");
        assert_eq!(rows[0].run, "r");
    }

    #[test]
    fn a_rows_function_excludes_a_list() {
        let e = parse(
            "export default { menus: { m: { rows: () => [], list: \"ls\", run: \"echo\" } } }",
        )
        .unwrap_err();
        assert!(e.message.contains("one of the two"), "{}", e.message);
    }

    #[test]
    fn rows_that_are_neither_array_nor_function_are_refused() {
        let e = parse("export default { menus: { m: { rows: \"no\" } } }").unwrap_err();
        assert!(
            e.message.contains("not an array of rows, or a function"),
            "{}",
            e.message
        );
    }

    #[test]
    fn a_computing_function_is_held_to_the_rows_shape() {
        let why = |source: &str| rows_of_source(source, "m").unwrap_err().message;
        let e = why("export default { menus: { m: { rows: () => [{ label: \"L\" }] } } }");
        assert!(e.contains("rows[0].run` is missing"), "{e}");
        let e = why("export default { menus: { m: { rows: () => \"no\" } } }");
        assert!(e.contains("`menus.m.rows` is not an array of rows"), "{e}");
        let e = why("export default { menus: { m: { rows: () => { throw \"gone\" } } } }");
        assert!(e.contains("gone"), "{e}");
        // The menu the function belongs to is gone from the settings.
        let e = why("export default {}");
        assert!(e.contains("`menus` is not an object of menus"), "{e}");
    }

    #[test]
    fn the_preview_is_on_by_default_and_a_menu_asks_for_it() {
        let config = Config::default();
        assert!(config.preview);
        assert!(config.preview_roots.is_empty());
        let config = parse(
            "export default { preview: false, \
             preview_roots: [\"/home/u/pictures\"], menus: { wall: { \
             rows: [{ label: \"L\", run: \"r\" }], preview: true } } }",
        )
        .unwrap();
        assert!(!config.preview);
        assert_eq!(config.preview_roots, ["/home/u/pictures".to_owned()]);
        assert!(config.menus[0].preview);
    }

    #[test]
    fn the_preview_roots_are_directories() {
        let e = parse("export default { preview_roots: \"no\" }").unwrap_err();
        assert!(
            e.message
                .contains("`preview_roots` is not a list of directories"),
            "{}",
            e.message
        );
        let e = parse("export default { preview_roots: [\"\"] }").unwrap_err();
        assert!(
            e.message.contains("`preview_roots[0]` is not a directory"),
            "{}",
            e.message
        );
    }

    #[test]
    fn a_row_carries_the_keys_beyond_enter() {
        let config = parse(
            "export default { menus: { m: { rows: [{ label: \"L\", run: \"r\", ctrl: \"cr\", tab: \"tr\" }] } } }",
        )
        .unwrap();
        let MenuRows::Written(rows) = &config.menus[0].rows else {
            panic!("the written rows are gone");
        };
        assert_eq!(
            rows[0].alternates,
            vec![
                (Key::ControlEnter, "cr".to_owned()),
                (Key::Tab, "tr".to_owned())
            ]
        );
    }

    #[test]
    fn a_row_key_beyond_the_rows_shape_is_refused() {
        let message = parse(
            "export default { menus: { m: { rows: [{ label: \"L\", run: \"r\", enter: \"e\" }] } } }",
        )
        .unwrap_err()
        .message;
        assert!(
            message.contains(
                "`menus.m.rows[0].enter` is not a setting (label, keywords, run, ctrl, shift, alt, tab)"
            ),
            "{message}"
        );
    }

    #[test]
    fn a_listed_menu_carries_the_keys_beyond_enter() {
        let config = parse(
            "export default { menus: { m: { list: \"ls\", run: \"echo {label}\", ctrl_run: \"echo c {payload}\" } } }",
        )
        .unwrap();
        assert_eq!(
            menu_alt(&config.menus[0]),
            Some((
                Key::ControlEnter,
                Run::Template("echo c {payload}".to_owned())
            ))
        );
    }

    #[test]
    fn a_rows_menu_carries_no_alt_run() {
        let message = parse(
            "export default { menus: { m: { rows: [{ label: \"L\", run: \"r\" }], ctrl_run: \"echo c\" } } }",
        )
        .unwrap_err()
        .message;
        assert!(
            message.contains(
                "`menus.m.ctrl_run` is the line a listed row runs: `rows` carry their own"
            ),
            "{message}"
        );
    }

    #[test]
    fn a_menu_names_the_keys_that_keep_the_box_open() {
        let config = parse(
            "export default { menus: { m: { list: \"ls\", run: \"echo {label}\", keep_open: [\"tab\", \"enter\"] } } }",
        )
        .unwrap();
        assert_eq!(config.menus[0].keep_open, vec![Key::Tab, Key::Enter]);
        // Without it, every key closes the box as it runs.
        let config =
            parse("export default { menus: { m: { list: \"ls\", run: \"echo {label}\" } } }")
                .unwrap();
        assert!(config.menus[0].keep_open.is_empty());
    }

    #[test]
    fn a_keep_open_of_no_keys_is_refused() {
        let message = parse(
            "export default { menus: { m: { list: \"ls\", run: \"echo {label}\", keep_open: [\"nope\"] } } }",
        )
        .unwrap_err()
        .message;
        assert!(
            message.contains("`menus.m.keep_open[0]` is not a key (enter, ctrl, shift, alt, tab)"),
            "{message}"
        );
        let message = parse(
            "export default { menus: { m: { list: \"ls\", run: \"echo {label}\", keep_open: \"tab\" } } }",
        )
        .unwrap_err()
        .message;
        assert!(
            message.contains("`menus.m.keep_open` is not a list of keys"),
            "{message}"
        );
    }

    fn run_line_of(
        module: &str,
        name: &str,
        label: &str,
        payload: &str,
        shown: Option<&str>,
    ) -> Result<String, Error> {
        let say = |message: String| Error {
            message: format!("config.ts: {message}"),
        };
        with_export(Path::new("config.ts"), module, |ctx, root| {
            run_line(ctx, root, name, label, payload, shown, &say)
        })
    }

    #[test]
    fn a_run_may_be_a_function_of_the_row_s_words() {
        let config = parse(
            "export default { menus: { m: { list: \"ls\", run: (row) => \"x \" + row.payload } } }",
        )
        .unwrap();
        assert!(matches!(config.menus[0].run, Some(Run::Computed)));
        let config =
            parse("export default { menus: { m: { list: \"ls\", run: \"x {payload}\" } } }")
                .unwrap();
        assert!(matches!(config.menus[0].run, Some(Run::Template(_))));
    }

    #[test]
    fn a_run_function_answers_with_the_row_s_words_quoted() {
        let module = compile(
            Path::new("config.ts"),
            "export default { menus: { m: { list: \"ls\", run: ({ label, payload, shown }) => label + \"|\" + payload + \"|\" + shown } } }",
        )
        .unwrap();
        // The words arrive quoted whole, the label among them.
        let line = run_line_of(&module, "m", "L", "/x/b/p c", None).unwrap();
        assert_eq!(line, "'L'|'/x/b/p c'|'/x/b/p c'");
        // A third field stands in for the payload's absence.
        let line = run_line_of(&module, "m", "L", "/x/b/p", Some("/x/t/p.png")).unwrap();
        assert_eq!(line, "'L'|'/x/b/p'|'/x/t/p.png'");
    }

    #[test]
    fn a_run_function_s_faults_leave_a_clear_word() {
        let module = compile(
            Path::new("config.ts"),
            "export default { menus: { m: { list: \"ls\", run: () => { throw new Error(\"gone\") } } } }",
        )
        .unwrap();
        let message = run_line_of(&module, "m", "L", "P", None)
            .unwrap_err()
            .message;
        assert!(message.contains("`menus.m.run` said"), "{message}");
        assert!(message.contains("gone"), "{message}");
        let module = compile(
            Path::new("config.ts"),
            "export default { menus: { m: { list: \"ls\", run: () => 5 } } }",
        )
        .unwrap();
        let message = run_line_of(&module, "m", "L", "P", None)
            .unwrap_err()
            .message;
        assert!(
            message.contains("`menus.m.run` is not a line for the shell"),
            "{message}"
        );
        let module = compile(
            Path::new("config.ts"),
            "export default { menus: { m: { list: \"ls\", run: () => \"\" } } }",
        )
        .unwrap();
        let message = run_line_of(&module, "m", "L", "P", None)
            .unwrap_err()
            .message;
        assert!(message.contains("`menus.m.run` is empty"), "{message}");
    }

    #[test]
    fn a_run_that_is_neither_word_nor_function_is_refused() {
        let message = parse("export default { menus: { m: { list: \"ls\", run: 5 } } }")
            .unwrap_err()
            .message;
        assert!(
            message.contains(
                "`menus.m.run` is the line a listed row runs, or a function of the row's words"
            ),
            "{message}"
        );
        // A function of a `rows` menu carries nothing listed to run.
        let message = parse(
            "export default { menus: { m: { rows: [{ label: \"L\", run: \"r\" }], run: () => \"x\" } } }",
        )
        .unwrap_err()
        .message;
        assert!(
            message.contains("`menus.m.run` is the line a listed row runs: `rows` carry their own"),
            "{message}"
        );
    }

    #[test]
    fn a_define_config_wrapping_is_seen_through() {
        let config = parse(
            "export default defineConfig({ menus: { m: { rows: [{ label: \"L\", run: \"r\" }] } } })",
        )
        .unwrap();
        let MenuRows::Written(rows) = &config.menus[0].rows else {
            panic!("the menu's rows are not written rows");
        };
        assert_eq!(rows[0].label, "L");
        assert_eq!(rows[0].run, "r");
    }

    #[test]
    fn the_schema_names_every_setting_the_launcher_reads() {
        let schema = include_str!("../mdrv-launch.d.ts");
        for word in [
            "prompt",
            "font",
            "font_size",
            "line_height",
            "width",
            "gap",
            "clearance",
            "corner",
            "max_rows",
            "close_after",
            "caret",
            "watch",
            "terminal",
            "preview_roots",
            "windows",
            "menus",
            "preview",
            "colors",
            "shadow",
        ] {
            assert!(
                schema.contains(&format!("{word}?")),
                "the schema does not name the setting `{word}`"
            );
        }
        for word in [
            "prompt",
            "preview",
            "rows",
            "list",
            "run",
            "ctrl_run",
            "shift_run",
            "alt_run",
            "tab_run",
            "keep_open",
        ] {
            assert!(
                schema.contains(&format!("{word}?")),
                "the schema does not name the menu setting `{word}`"
            );
        }
        for word in [
            "label:",
            "keywords?",
            "run:",
            "ctrl?",
            "shift?",
            "alt?",
            "tab?",
            "payload:",
            "shown:",
        ] {
            assert!(
                schema.contains(word),
                "the schema does not name the row's field `{word}`"
            );
        }
        assert!(
            schema.contains("declare function defineConfig"),
            "the schema does not declare `defineConfig`"
        );
    }
}
