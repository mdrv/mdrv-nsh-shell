//! The launcher's CLI: no argument runs it; a word is a command for the
//! launcher that is already running (`mdrv-launch toggle`, from the
//! compositor's bind), optionally naming a source (`mdrv-launch toggle
//! windows`).

use std::{io::Read as _, process::Termination};

use clap::{Parser, Subcommand};
use mdrv_launch::ipc;

#[derive(Debug, Parser)]
#[command(
    name = "mdrv-launch",
    version,
    about = "A run box in a corner of the screen"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Open the launcher when it is closed, close it when it is open.
    Toggle {
        /// The source to show: `apps` (the default), `windows`, or a
        /// menu of the settings file.
        #[arg(value_name = "SOURCE")]
        source: Option<String>,
    },
    /// Open the launcher.
    Show {
        /// The source to show: `apps` (the default), `windows`, or a
        /// menu of the settings file.
        #[arg(value_name = "SOURCE")]
        source: Option<String>,
    },
    /// Close the launcher.
    Hide,
    /// Read the configuration file again and apply it.
    Reload,
    /// Check the settings file: the launcher's own rules, and the
    /// TypeScript's when `tsc` is installed.
    Check,
    /// Choose one of the lines read from the standard input, the pick
    /// printed to the standard output: a dmenu.
    Dmenu {
        /// The prompt shown over the lines.
        #[arg(short, value_name = "PROMPT")]
        prompt: Option<String>,
    },
}

fn main() {
    let cli = Cli::parse();
    let Some(command) = cli.command else {
        run();
        return;
    };
    let Some(path) = ipc::socket_path() else {
        log::error!("there is no runtime directory to find the launcher's socket in");
        std::process::exit(2);
    };
    let (command, source) = match command {
        Command::Check => {
            check();
            return;
        }
        Command::Dmenu { prompt } => {
            dmenu(&path, prompt.as_deref());
            return;
        }
        Command::Toggle { source } => (ipc::Command::Toggle, source),
        Command::Show { source } => (ipc::Command::Show, source),
        Command::Hide => (ipc::Command::Hide, None),
        Command::Reload => (ipc::Command::Reload, None),
    };
    if let Err(e) = ipc::send(&path, ipc::Word { command, source }) {
        log::error!("the launcher is not answering on {}: {e}", path.display());
        std::process::exit(2);
    }
}

/// The checker: the launcher's own rules on the settings file, and
/// the TypeScript's when `tsc` is there to apply them.
fn check() {
    env_logger::init();
    // The schema the running launcher keeps beside the settings, so
    // what `tsc` reads are this binary's rules even when it is not
    // running.
    if let Err(e) = mdrv_launch::write_schema() {
        log::error!("the schema cannot be written: {e}");
        std::process::exit(2);
    }
    let mut ok = true;
    match mdrv_launch::check_settings() {
        Ok(()) => println!("settings: ok"),
        Err(message) => {
            eprintln!("{message}");
            ok = false;
        }
    }
    match mdrv_launch::settings_dir() {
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
        None => println!("typescript: no settings directory to point tsc at"),
    }
    if !ok {
        std::process::exit(1);
    }
}

/// The dmenu: the lines on the standard input are the rows of the box,
/// the picked one printed whole — nothing at all and a failing status
/// when the box is put away without a pick. A pipe of nothing asks
/// nothing.
fn dmenu(path: &std::path::Path, prompt: Option<&str>) {
    env_logger::init();
    let mut text = String::new();
    if std::io::stdin().read_to_string(&mut text).is_err() {
        log::error!("the lines on the standard input are not text");
        std::process::exit(2);
    }
    let lines: Vec<String> = text.lines().map(str::to_owned).collect();
    if lines.is_empty() {
        std::process::exit(1);
    }
    match ipc::ask(path, prompt, &lines) {
        Ok(Some(picked)) => println!("{picked}"),
        Ok(None) => std::process::exit(1),
        Err(e) => {
            log::error!("the launcher is not answering on {}: {e}", path.display());
            std::process::exit(2);
        }
    }
}

/// The launcher itself: an engine, its window, and the state in between.
fn run() {
    env_logger::init();
    // One launcher at a time. The daemon holds the lock itself, with a
    // std file (opened close-on-exec): an app the launcher starts would
    // inherit a wrapper's lock and keep it past its own start, and no
    // second launcher would ever open again.
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("/tmp/mdrv-launch.lock")
        .expect("the launcher's lock file opens");
    if lock.try_lock().is_err() {
        eprintln!("mdrv-launch: another launcher holds /tmp/mdrv-launch.lock");
        std::process::exit(2);
    }
    // The schema beside the settings: what an editor types of them
    // walks with this binary's rules. A failure of it is no reason to
    // stay closed.
    if let Err(e) = mdrv_launch::write_schema() {
        log::warn!("the schema cannot be written: {e}");
    }
    nsh_platform_linux::run_app(
        nsh_platform_linux::AppSource::Rust(
            // Everything but the windows grant, which carries the
            // keyboard-exclusive layer window and its click-through.
            nsh_platform_linux::Root::of::<mdrv_launch::Launch>().capabilities({
                use nsh_core::access::Capabilities;
                let mut capabilities = Capabilities::all();
                if let Some(windows) = capabilities.windows.as_mut() {
                    windows.overlay = true;
                }
                // The preview reads what it shows: an entry's or a
                // window's theme icon from the icon theme's directories
                // (the lookup walks the XDG set, so the roots name the
                // same directories), and a menu row's picture from the
                // directories the settings name. Like `watch`, a change
                // of them waits for the launcher to start again.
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
                    .chain(mdrv_launch::preview_roots())
                    .collect();
                capabilities
            }),
        ),
        nsh_platform_linux::AppOptions {
            app_id: "dev.mdrv.launch".into(),
            title: "Launch".into(),
            size: (480, 320),
            ..Default::default()
        },
    )
    .report();
}
