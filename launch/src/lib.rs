//! The launcher: a small text-only run box tucked in a corner of the
//! screen (the bottom right unless the settings say otherwise), the way
//! `tofi` was but without losing the screen's middle. It lists the
//! desktop's applications as text alone — no icons — filters them as one
//! types, and runs the chosen one.
//!
//! While its window is open the keyboard is the launcher's alone
//! (layer-shell `keyboard: exclusive`): typing goes to the query, Up and
//! Down move the highlight, Return runs, Escape puts it away, and the
//! compositor's own bind (`super+p` → `mdrv-launch toggle`) closes it
//! again. Left alone it closes itself after a moment of no typing (five
//! seconds unless the settings say otherwise).
//!
//! The box lists one *source* at a time ([`source`]): the applications
//! ([`apps`]) by default; the compositor's open windows
//! ([`windows`]) by `mdrv-launch toggle windows`; and every menu of the
//! settings file ([`menus`]) — rows written there, or the lines a command
//! lists, run through a line of the settings when picked — by
//! `mdrv-launch toggle <menu>`. A `/` typed first swaps the rows for the
//! sources themselves, and naming one switches to it; Backspace on an
//! empty line puts the launcher away. A pipe of lines makes a dmenu of
//! the box: `some-list | mdrv-launch dmenu` shows the lines, and the
//! picked one comes back to the pipe ([`dmenu`]).
//!
//! While the keys hold a row that shows something — a menu row's
//! picture, an entry's or a window's theme icon — it draws in a window
//! of its own right above the box, the box's size (`preview: false`
//! puts that window away).
//!
//! `shell` owns the state, `config` the settings file
//! (`~/.config/mdrv-launch/config.ts`), `ui` the look, and `ipc` the
//! command socket (`mdrv-launch toggle`). Beside the settings it
//! keeps its TypeScript schema ([`write_schema`]), and
//! `mdrv-launch check` applies the settings' rules ([`check_settings`])
//! and, when `tsc` is installed, the schema's too.

#[native_module("mdrv-launch/native")]
fn native(registry: &mut Registry) {
    registry.register::<Launch>();
}

use nsh_core::prelude::*;

pub mod apps;
pub mod config;
mod dmenu;
pub mod ipc;
mod menus;
mod shell;
mod source;
mod ui;
mod windows;

pub use shell::Launch;

/// The directories the settings let the preview read pictures from
/// (`preview_roots`), read once here: the launcher's read grant when it
/// starts. A change of them waits for the launcher to start again.
pub fn preview_roots() -> Vec<String> {
    config::path()
        .map(|path| {
            config::read(&path)
                .map(|found| found.preview_roots)
                .unwrap_or_default()
        })
        .unwrap_or_default()
}

/// The settings' directory, or none when `HOME` is not known.
pub fn settings_dir() -> Option<std::path::PathBuf> {
    config::dir()
}

/// Writes the settings' TypeScript schema beside them —
/// `mdrv-launch.d.ts` and a `tsconfig.json` that reads it — so what an
/// editor types of the settings walks with this binary's rules. Both
/// are written only when they differ from what is there.
pub fn write_schema() -> std::io::Result<()> {
    let Some(dir) = config::dir() else {
        return Err(std::io::Error::other(
            "the settings' directory is not known",
        ));
    };
    std::fs::create_dir_all(&dir)?;
    const TSCONFIG: &str = r#"{
  "compilerOptions": {
    "strict": true,
    "noEmit": true,
    "target": "es2022",
    "module": "esnext",
    "moduleResolution": "bundler",
    "skipLibCheck": true
  },
  "files": ["config.ts", "mdrv-launch.d.ts"]
}
"#;
    write_if_changed(
        &dir.join("mdrv-launch.d.ts"),
        include_str!("../mdrv-launch.d.ts"),
    )?;
    write_if_changed(&dir.join("tsconfig.json"), TSCONFIG)?;
    Ok(())
}

fn write_if_changed(path: &std::path::Path, contents: &str) -> std::io::Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|had| had == contents) {
        return Ok(());
    }
    std::fs::write(path, contents)
}

/// The launcher's own rules on the settings file — what the daemon
/// refuses at load, nothing of the types.
pub fn check_settings() -> Result<(), String> {
    let path = config::path().ok_or_else(|| "the settings' directory is not known".to_owned())?;
    config::read(&path).map(|_| ()).map_err(|e| e.message)
}
