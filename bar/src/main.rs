//! The bar's binary: with no arguments it is the bar; with one it sends a
//! command to the bar that is already running (`mdrv-bar toggle`, `osk`,
//! `top`, `flip`, `reload`, …), as `qs ipc call bar toggle` did for the
//! QuickShell bar, so a compositor key binding can drive it.

use clap::Parser;
use mdrv_bar::{
    ipc::{self, Command},
    write_schema,
};

/// The bar: a strip along an edge of every screen, and the on-screen
/// keyboard. Run with a command below to drive the bar that is already
/// running.
#[derive(Debug, Parser)]
#[command(name = "mdrv-bar", version, about, arg_required_else_help = true)]
struct Cli {
    /// What to ask of the running bar.
    #[command(subcommand)]
    command: Command,
}

fn main() -> std::process::ExitCode {
    match Cli::try_parse() {
        // No arguments at all: be the bar (`arg_required_else_help` turns
        // that into the help error, which is the daemon's cue).
        Err(error)
            if error.kind() == clap::error::ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand =>
        {
            run()
        }
        // A command for the running bar; clap has validated the word and
        // answers `--help` and a wrong word itself.
        Ok(cli) => {
            if cli.command == Command::Check {
                check();
            }
            send(cli.command)
        }
        Err(error) => error.exit(),
    }
}

/// Applies the settings' rules and, when `tsc` is here, the types —
/// then leaves with 0 or 1 before any socket word is sent.
fn check() {
    env_logger::init();
    // The schema the running bar keeps beside the settings, so what
    // `tsc` reads are this binary's rules even when the bar is not
    // running.
    if let Err(e) = write_schema() {
        log::error!("the schema cannot be written: {e}");
        std::process::exit(2);
    }
    let mut ok = true;
    match mdrv_bar::check_settings() {
        Ok(()) => println!("settings: ok"),
        Err(message) => {
            eprintln!("{message}");
            ok = false;
        }
    }
    match mdrv_bar::settings_dir() {
        Some(dir) => {
            let tsconfig = dir.join("tsconfig.json");
            match std::process::Command::new("tsc")
                .arg("--noEmit")
                .arg("--pretty")
                .arg("false")
                .arg("-p")
                .arg(&tsconfig)
                .status()
            {
                Ok(status) if status.success() => println!("typescript: ok"),
                Ok(status) => {
                    eprintln!(
                        "typescript: tsc found faults ({})",
                        status.code().unwrap_or(-1)
                    );
                    ok = false;
                }
                Err(_) => {
                    println!("typescript: `tsc` is not here to run; the editor's types still hold")
                }
            }
        }
        None => println!("typescript: no settings' directory, so no types to check"),
    }
    if !ok {
        std::process::exit(1);
    }
}

/// Sends `command` to the bar's socket; a bar that is not running is the
/// error, and the exit code is 2.
fn send(command: Command) -> std::process::ExitCode {
    let Some(path) = ipc::socket_path() else {
        fail("there is no runtime directory, so no bar's socket to reach");
    };
    if let Err(e) = ipc::send(&path, command) {
        fail(&format!(
            "{}: {e}; no bar is running (`mdrv-bar` with no command starts one)",
            path.display()
        ));
    }
    std::process::ExitCode::SUCCESS
}

/// Says `message` to the user and leaves.
fn fail(message: &str) -> ! {
    env_logger::init();
    log::error!("{message}");
    std::process::exit(2)
}

/// Runs the bar: its services, its windows, and its socket.
fn run() -> std::process::ExitCode {
    use std::process::Termination;

    env_logger::init();
    if let Err(e) = write_schema() {
        log::warn!("the schema cannot be written: {e}");
    }
    nsh_platform_linux::run_app(
        // The clock's popup window is an always-open layer window that
        // lets the pointer through wherever nothing shows
        // (`pointerEvents`), which needs the windows capability's
        // `overlay`: click-through is granted only when declared.
        nsh_platform_linux::AppSource::Rust(
            nsh_platform_linux::Root::of::<mdrv_bar::Bar>().capabilities({
                let mut capabilities = nsh_core::access::Capabilities::all();
                if let Some(windows) = capabilities.windows.as_mut() {
                    windows.overlay = true;
                }
                // The workspace card reads its apps' theme icons from the
                // icon theme's directories; the icon lookup walks the XDG
                // set, so the read roots name the same directories.
                capabilities.fs.read = ["icons", "pixmaps"]
                    .into_iter()
                    .flat_map(|leaf| {
                        let home = std::env::var("HOME").unwrap_or_default();
                        [
                            format!("/usr/share/{leaf}"),
                            format!("/usr/local/share/{leaf}"),
                            format!("{home}/.local/share/{leaf}"),
                            format!("{home}/.{leaf}"),
                        ]
                    })
                    .collect();
                capabilities
            }),
        ),
        nsh_platform_linux::AppOptions {
            app_id: "dev.mdrv.bar".into(),
            title: "Bar".into(),
            size: (480, 320),
            ..Default::default()
        },
    )
    .report()
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn the_cli_has_the_socket_words() {
        for word in [
            "toggle", "show", "hide", "menu", "osk", "emoji", "top", "bottom", "left", "right",
            "flip", "reload", "check",
        ] {
            let cli = Cli::try_parse_from(["mdrv-bar", word]).unwrap();
            assert_eq!(cli.command.as_word(), word);
        }
        assert!(Cli::try_parse_from(["mdrv-bar", "reveal"]).is_err());
    }

    #[test]
    fn the_cli_is_documented() {
        Cli::command().debug_assert();
    }
}
