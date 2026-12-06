//! The bar's configuration: a TypeScript file the user writes
//! (`~/.config/mdrv-bar/config.ts`) with where the strip lies, how
//! see-through the strip and the keyboard are, and whether a change of the
//! file applies while the bar runs. `mdrv-bar reload` applies it by hand.
//!
//! nsh's own compiler removes the file's types (nothing is checked) and its
//! QuickJS runs it; `export default { … }` is then read one property at a
//! time, so the file may compute its values and needs no JSON. What the
//! file gets wrong is reported with its line, and the bar keeps the
//! settings it had.
//!
//! ```ts
//! export default defineConfig({
//!   position: "bottom", // "top", "left" or "right" too
//!   opacity: { bar: 0.72, keyboard: 1.0 },
//!   locale: "en", // or "id": the day and month the popup names
//!   watch: true,
//!   modules: ["workspaces", "clock"], // the rest stays off
//!   colors: { selected: "#64727d" }, // the roles not named keep theirs
//! });
//! ```
//!
//! The bar keeps its TypeScript schema (`mdrv-bar.d.ts`, a
//! `tsconfig.json`) beside the file, rewritten when they differ from
//! its rules, so an editor checks what is typed; `mdrv-bar check`
//! applies the bar's rules and, when `tsc` is installed, the types.
//! The `defineConfig` wrap is a global that is nothing at all, seen
//! through here so the editor has something to hold on to.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use rquickjs::{CatchResultExt, CaughtError, Context, Module, Runtime, Value};

use crate::{shell::Side, ui::theme::Palette};

/// A thing the strip may show, in the order the settings list them: one
/// left out is not shown, and the strip keeps its own ways out of view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    /// The workspaces of the bar's monitor.
    Workspaces,
    /// The active player's track (a horizontal edge only).
    Media,
    /// The active window's title, centered (a horizontal edge only).
    ActiveWindow,
    /// The tray's items.
    Tray,
    /// The battery.
    Battery,
    /// The memory and the GPU's memory.
    System,
    /// The clock, the date and the calendar.
    Clock,
    /// The way to the on-screen keyboard.
    Keyboard,
}

impl Part {
    /// The modules in the order the strip has shown them, before the
    /// settings could say otherwise.
    pub(crate) fn defaults() -> Vec<Self> {
        vec![
            Self::Workspaces,
            Self::Media,
            Self::ActiveWindow,
            Self::Tray,
            Self::Battery,
            Self::System,
            Self::Clock,
            Self::Keyboard,
        ]
    }

    /// The word the settings name it by.
    pub(crate) fn parse(word: &str) -> Option<Self> {
        match word.trim().to_ascii_lowercase().as_str() {
            "workspaces" => Some(Self::Workspaces),
            "media" => Some(Self::Media),
            "active_window" | "active-window" => Some(Self::ActiveWindow),
            "tray" => Some(Self::Tray),
            "battery" => Some(Self::Battery),
            "system" => Some(Self::System),
            "clock" => Some(Self::Clock),
            "keyboard" => Some(Self::Keyboard),
            _ => None,
        }
    }
}

/// The settings, as the file gives them or by default.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Config {
    /// The screen edge the strip lies on.
    pub(crate) side: Side,
    /// How much of the strip's color covers the desktop: 0 is see-through,
    /// 1 solid.
    pub(crate) bar: f32,
    /// The same for the keyboard's surface.
    pub(crate) keyboard: f32,
    /// The language the day and the month are named in.
    pub(crate) locale: Locale,
    /// Whether a change of the file applies while the bar runs. Read when
    /// the bar starts; `mdrv-bar reload` applies the file either way.
    pub(crate) watch: bool,
    /// Whether the card's power asks answer through a confirm card
    /// (default on): without one, a pressed glyph acts at once.
    pub(crate) power_confirm: bool,
    /// The colors of the strip, the settings' `colors` over the defaults.
    pub(crate) colors: Palette,
    /// The things the strip shows, in the settings' `modules` order.
    pub(crate) modules: Vec<Part>,
}

/// The language the popup's day and month are named in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Locale {
    /// English, as `Thu, 3 December 2026`.
    #[default]
    En,
    /// Indonesian, as `Kamis, 3 Desember 2026`.
    Id,
}

impl Locale {
    pub(crate) fn parse(word: &str) -> Option<Self> {
        match word.trim().to_ascii_lowercase().as_str() {
            "en" | "en-us" | "en_us" => Some(Self::En),
            "id" | "id-id" | "id_id" => Some(Self::Id),
            _ => None,
        }
    }
}

impl Config {
    /// The settings as a line for the log.
    pub(crate) fn describe(&self) -> String {
        format!(
            "the strip on the {} edge at {}, the keyboard at {}, days in {}, the file {}, the power {}, {} modules",
            self.side.name(),
            self.bar,
            self.keyboard,
            match self.locale {
                Locale::En => "English",
                Locale::Id => "Indonesian",
            },
            if self.watch { "watched" } else { "not watched" },
            if self.power_confirm {
                "confirms"
            } else {
                "acts at once"
            },
            self.modules.len(),
        )
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            side: Side::Bottom,
            bar: 0.72,
            keyboard: 1.0,
            locale: Locale::En,
            watch: true,
            power_confirm: true,
            colors: Palette::default(),
            modules: Part::defaults(),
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

/// The bar's configuration directory.
pub(crate) fn dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .map(|base| base.join("mdrv-bar"))
}

/// The config's file: `config.ts` in the bar's directory.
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

/// What the bar starts with: the settings, and the file to watch (none
/// when the machine has no configuration directory). A file that is wrong
/// is reported, and the defaults apply.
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
        .name("mdrv-bar-config".into())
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

/// Reads the file again, from a thread, and hands the bar the result
/// through `commands`: the engine thread waits on neither the disk nor the
/// compiler. No file (no configuration directory) only says so.
pub(crate) fn reload(commands: crate::ipc::Commands) {
    let Some(path) = path() else {
        log::warn!("there is no configuration file to reload");
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("mdrv-bar-config".into())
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
    let module = nsh_bundler::compile_module(name, source, &[]).map_err(|e| Error {
        message: format!("{}: {e}", path.display()),
    })?;
    run(path, &module)
}

/// Reads `export default` out of the compiled `module`.
fn run(path: &Path, module: &str) -> Result<Config, Error> {
    let say = |message: String| Error {
        message: format!("{}: {message}", path.display()),
    };
    let runtime = Runtime::new().map_err(|e| say(format!("QuickJS: {e}")))?;
    let context = Context::full(&runtime).map_err(|e| say(format!("QuickJS: {e}")))?;
    context.with(|ctx| {
        let failed = |e: CaughtError<'_>| say(describe(e));
        // `defineConfig`, a global that is nothing at all: the settings
        // may wrap themselves in it so an editor checks their shape, and
        // here it is seen through.
        ctx.eval::<(), _>("globalThis.defineConfig = (config) => config")
            .map_err(|e| say(format!("QuickJS: {e}")))?;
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

        let mut config = Config::default();
        for key in root.keys::<String>() {
            let key = key.catch(&ctx).map_err(failed)?;
            match key.as_str() {
                "position" => {
                    let value: Option<Value> = root.get("position").catch(&ctx).map_err(failed)?;
                    let value = value.ok_or_else(|| say("`position` is missing".to_owned()))?;
                    let word = value.get::<String>().unwrap_or_default();
                    config.side = Side::parse(&word).ok_or_else(|| {
                        let shown = value
                            .get::<String>()
                            .map(|word| format!("{word:?}"))
                            .unwrap_or_else(|_| {
                                value
                                    .get::<f64>()
                                    .map(|number| number.to_string())
                                    .unwrap_or_else(|_| "neither a word nor a number".to_owned())
                            });
                        say(format!("`position` is {shown}: bottom, top, left or right"))
                    })?;
                }
                "locale" => {
                    let value: Option<Value> = root.get("locale").catch(&ctx).map_err(failed)?;
                    let value = value.ok_or_else(|| say("`locale` is missing".to_owned()))?;
                    let word = value.get::<String>().unwrap_or_default();
                    config.locale = Locale::parse(&word).ok_or_else(|| {
                        let shown = value
                            .get::<String>()
                            .map(|word| format!("{word:?}"))
                            .unwrap_or_else(|_| "neither a word nor a number".to_owned());
                        say(format!("`locale` is {shown}: en or id"))
                    })?;
                }
                "opacity" => {
                    let value: Value = root.get("opacity").catch(&ctx).map_err(failed)?;
                    let value = value
                        .as_object()
                        .ok_or_else(|| say("`opacity` is not an object".to_owned()))?;
                    for key in value.keys::<String>() {
                        let key = key.catch(&ctx).map_err(failed)?;
                        let number: Option<f64> =
                            value.get(key.as_str()).catch(&ctx).map_err(failed)?;
                        let number =
                            number.ok_or_else(|| say(format!("`opacity.{key}` is missing")))?;
                        let alpha = number as f32;
                        if !(0.0..=1.0).contains(&alpha) {
                            return Err(say(format!(
                                "`opacity.{key}` is {number}: between 0 and 1"
                            )));
                        }
                        match key.as_str() {
                            "bar" => config.bar = alpha,
                            "keyboard" => config.keyboard = alpha,
                            _ => {
                                return Err(say(format!(
                                    "`opacity.{key}` is not a setting (bar, keyboard)"
                                )));
                            }
                        }
                    }
                }
                "watch" => {
                    let watch: Option<bool> = root.get("watch").catch(&ctx).map_err(failed)?;
                    config.watch = watch.ok_or_else(|| say("`watch` is missing".to_owned()))?;
                }
                "power" => {
                    let value: Value = root.get("power").catch(&ctx).map_err(failed)?;
                    let value = value
                        .as_object()
                        .ok_or_else(|| say("`power` is not an object".to_owned()))?;
                    for key in value.keys::<String>() {
                        let key = key.catch(&ctx).map_err(failed)?;
                        if key != "confirm" {
                            return Err(say(format!("`power.{key}` is not a setting (confirm)")));
                        }
                        let confirm: Option<bool> =
                            value.get("confirm").catch(&ctx).map_err(failed)?;
                        config.power_confirm =
                            confirm.ok_or_else(|| say("`power.confirm` is missing".to_owned()))?;
                    }
                }
                "colors" => {
                    let value: Value = root.get("colors").catch(&ctx).map_err(failed)?;
                    let value = value
                        .as_object()
                        .ok_or_else(|| say("`colors` is not an object of colors".to_owned()))?;
                    for key in value.keys::<String>() {
                        let key = key.catch(&ctx).map_err(failed)?;
                        let word: Option<String> =
                            value.get(key.as_str()).catch(&ctx).map_err(failed)?;
                        let word = word
                            .ok_or_else(|| say(format!("`colors.{key}` is missing")))?;
                        let paint = |word: &str| {
                            crate::ui::theme::color(word).ok_or_else(|| {
                                say(format!(
                                    "`colors.{key}` is {word:?}: #rgb, #rgba, #rrggbb or #rrggbbaa"
                                ))
                            })
                        };
                        match key.as_str() {
                            "bar" => config.colors.bar = paint(&word)?,
                            "surface" => config.colors.surface = paint(&word)?,
                            "text" => config.colors.text = paint(&word)?,
                            "muted" => config.colors.muted = paint(&word)?,
                            "separator" => config.colors.separator = paint(&word)?,
                            "hover" => config.colors.hover = paint(&word)?,
                            "active" => config.colors.active = paint(&word)?,
                            "selected" => config.colors.selected = paint(&word)?,
                            "urgent" => config.colors.urgent = paint(&word)?,
                            "focus" => config.colors.focus = paint(&word)?,
                            "key" => config.colors.key = paint(&word)?,
                            "key_action" => config.colors.key_action = paint(&word)?,
                            "border" => config.colors.border = paint(&word)?,
                            "critical" => config.colors.critical = paint(&word)?,
                            "warning" => config.colors.warning = paint(&word)?,
                            "charging" => config.colors.charging = paint(&word)?,
                            _ => {
                                return Err(say(format!(
                                    "`colors.{key}` is not a setting (bar, surface, text, muted, separator, \
                                     hover, active, selected, urgent, focus, key, key_action, border, \
                                     critical, warning, charging)"
                                )));
                            }
                        }
                    }
                }
                "modules" => {
                    let value: Value = root.get("modules").catch(&ctx).map_err(failed)?;
                    let list = value
                        .as_array()
                        .ok_or_else(|| say("`modules` is a list of modules".to_owned()))?;
                    let mut modules = Vec::new();
                    for nth in 0..list.len() {
                        let item: Value = list.get(nth).catch(&ctx).map_err(failed)?;
                        let word: Option<String> = item
                            .get::<String>()
                            .ok()
                            .filter(|word| !word.trim().is_empty());
                        let module = word
                            .as_deref()
                            .and_then(Part::parse)
                            .ok_or_else(|| {
                                say(format!(
                                    "`modules[{nth}]` is a module: workspaces, media, active_window, \
                                     tray, battery, system, clock or keyboard"
                                ))
                            })?;
                        modules.push(module);
                    }
                    config.modules = modules;
                }
                other => {
                    return Err(say(format!(
                        "`{other}` is not a setting (position, opacity, locale, watch, power, \
                         colors, modules)"
                    )));
                }
            }
        }
        Ok(config)
    })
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
        super::parse(Path::new("/tmp/mdrv-bar/config.ts"), source)
    }

    #[test]
    fn a_file_without_settings_is_the_default() {
        assert_eq!(parse("export default {};"), Ok(Config::default()));
    }

    #[test]
    fn the_power_says_whether_a_word_asks_again() {
        let config = parse("export default { power: { confirm: false } };").unwrap();
        assert!(!config.power_confirm);
        let error = parse("export default { power: { nope: true } };").unwrap_err();
        assert!(error.message.contains("`power.nope` is not a setting"));
    }

    #[test]
    fn the_settings_are_read_from_the_default_export() {
        let config = parse(
            "const alpha: number = 0.5;\n\
             export default { position: 'top', opacity: { bar: alpha, keyboard: 1 - alpha }, watch: false };",
        )
        .unwrap();
        assert_eq!(config.side, Side::Top);
        assert_eq!(config.bar, 0.5);
        assert_eq!(config.keyboard, 0.5);
        assert!(config.power_confirm);
        assert!(!config.watch);
    }

    #[test]
    fn a_missing_file_is_the_default_and_a_wrong_one_says_why() {
        assert_eq!(
            read(Path::new("/tmp/mdrv-bar/does-not-exist.ts")).unwrap(),
            Config::default()
        );
        let wrong = parse("export default { position: 'middle' };").unwrap_err();
        assert!(
            wrong.message.contains("`position` is \"middle\""),
            "{wrong}"
        );
        let wrong = parse("export default { opacity: { bar: 2 } };").unwrap_err();
        assert!(wrong.message.contains("`opacity.bar` is 2"), "{wrong}");
        let wrong = parse("export default { colour: 'red' };").unwrap_err();
        assert!(
            wrong.message.contains("`colour` is not a setting"),
            "{wrong}"
        );
        let wrong = parse("export default { position: 4 };").unwrap_err();
        assert!(wrong.message.contains("`position` is 4"), "{wrong}");
    }

    #[test]
    fn the_colors_name_their_roles() {
        let config =
            parse("export default { colors: { text: '#e6e6e6', bar: '#2b303ccc' } };").unwrap();
        assert_eq!(
            config.colors.text,
            crate::ui::theme::color("#e6e6e6").unwrap()
        );
        let error = parse("export default { colors: { ink: 'red' } };").unwrap_err();
        assert!(
            error.message.contains("`colors.ink` is not a setting"),
            "{error}"
        );
        let error = parse("export default { colors: { text: 'red' } };").unwrap_err();
        assert!(
            error.message.contains("`colors.text` is \"red\""),
            "{error}"
        );
        let error = parse("export default { colors: 'red' };").unwrap_err();
        assert!(
            error
                .message
                .contains("`colors` is not an object of colors"),
            "{error}"
        );
    }

    #[test]
    fn the_modules_list_what_the_strip_shows() {
        let config = parse("export default { modules: ['workspaces', 'clock'] };").unwrap();
        assert_eq!(config.modules, vec![Part::Workspaces, Part::Clock]);
        let error = parse("export default { modules: ['fortune'] };").unwrap_err();
        assert!(
            error.message.contains("`modules[0]` is a module"),
            "{error}"
        );
        let error = parse("export default { modules: 'clock' };").unwrap_err();
        assert!(
            error.message.contains("`modules` is a list of modules"),
            "{error}"
        );
    }

    #[test]
    fn a_file_that_does_not_compile_reports_its_line() {
        let wrong = parse("export default { position: ").unwrap_err();
        assert!(
            wrong.message.contains("/tmp/mdrv-bar/config.ts:"),
            "{wrong}"
        );
    }

    #[test]
    fn a_file_that_throws_reports_the_exception() {
        let wrong = parse("throw new Error('no config today');").unwrap_err();
        assert!(wrong.message.contains("no config today"), "{wrong}");
        let wrong = parse("export default 4;").unwrap_err();
        assert!(
            wrong.message.contains("`export default` is not an object"),
            "{wrong}"
        );
    }

    #[test]
    fn a_define_config_wrapping_is_seen_through() {
        let config =
            parse("export default defineConfig({ position: 'left', colors: { text: '#fff' } });")
                .unwrap();
        assert_eq!(config.side, Side::Left);
        assert_eq!(
            config.colors.text.light,
            crate::ui::theme::colors::TEXT.light
        );
    }

    #[test]
    fn the_schema_names_every_setting_the_bar_reads() {
        let schema = include_str!("../mdrv-bar.d.ts");
        for word in [
            "position", "opacity", "locale", "watch", "power", "colors", "modules",
        ] {
            assert!(
                schema.contains(&format!("{word}?")),
                "the schema does not name the setting `{word}`"
            );
        }
        for role in [
            "bar",
            "surface",
            "text",
            "muted",
            "separator",
            "hover",
            "active",
            "selected",
            "urgent",
            "focus",
            "key",
            "key_action",
            "border",
            "critical",
            "warning",
            "charging",
        ] {
            assert!(
                schema.contains(&format!("{role}?: string")),
                "the schema does not name the color role `{role}`"
            );
        }
        for name in [
            "workspaces",
            "media",
            "active_window",
            "tray",
            "battery",
            "system",
            "clock",
            "keyboard",
        ] {
            assert!(
                schema.contains(&format!("\"{name}\"")) || schema.contains(&format!("'{name}'")),
                "the schema does not name the module `{name}`"
            );
        }
        assert!(
            schema.contains("declare function defineConfig"),
            "the schema does not declare `defineConfig`"
        );
    }

    #[test]
    fn a_change_of_the_file_is_reported() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.ts");
        std::fs::write(&path, "export default { position: 'left' };").unwrap();
        let (sent, received) = std::sync::mpsc::channel();
        watch(path.clone(), Duration::from_millis(20), move |result| {
            sent.send(result).unwrap();
        });
        assert!(received.recv_timeout(Duration::from_millis(150)).is_err());
        std::fs::write(&path, "export default { position: 'right' };").unwrap();
        let result = received.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(result.unwrap().side, Side::Right);
    }
}
