//! The bar: a touch-friendly strip along the bottom edge of every screen
//! on Hyprland, in Rust only, and an on-screen keyboard above it. The strip
//! shows the workspaces, the active window, the media, the tray, the
//! battery and the clock; memory is to come.
//!
//! `shell` owns the strip's windows, `osk` the keyboard's, `modules` what
//! the strip shows, and `ui` the look every module composes. The bar
//! keeps its TypeScript schema ([`write_schema`]) beside the settings,
//! and `mdrv-bar check` applies the settings' rules ([`check_settings`])
//! and, when `tsc` is installed, the types.

#[native_module("mdrv-bar/native")]
fn native(registry: &mut Registry) {
    registry.register::<Bar>();
}

use nsh_core::prelude::*;

pub mod config;
pub mod ipc;
mod modules;
mod osk;
mod shell;
mod ui;

pub use shell::Bar;

/// Writes the settings' TypeScript schema beside them —
/// `mdrv-bar.d.ts` and a `tsconfig.json` that reads it — so what an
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
  "files": ["config.ts", "mdrv-bar.d.ts"]
}
"#;
    write_if_changed(&dir.join("mdrv-bar.d.ts"), include_str!("../mdrv-bar.d.ts"))?;
    write_if_changed(&dir.join("tsconfig.json"), TSCONFIG)?;
    Ok(())
}

fn write_if_changed(path: &std::path::Path, contents: &str) -> std::io::Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|had| had == contents) {
        return Ok(());
    }
    std::fs::write(path, contents)
}

/// The settings' directory, or none when `HOME` is not known.
pub fn settings_dir() -> Option<std::path::PathBuf> {
    config::dir()
}

/// The bar's own rules on the settings file — what the daemon refuses
/// at load, nothing of the types.
pub fn check_settings() -> Result<(), String> {
    let path = config::path().ok_or_else(|| "the settings' directory is not known".to_owned())?;
    config::read(&path).map(|_| ()).map_err(|e| e.message)
}
