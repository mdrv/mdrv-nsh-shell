//! The launcher's CLI: no argument runs it; a word is a command for the
//! launcher that is already running (`mdrv-launch toggle`, from the
//! compositor's bind).

use clap::{Parser, Subcommand};
use std::process::Termination;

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
    Toggle,
    /// Open the launcher.
    Show,
    /// Close the launcher.
    Hide,
    /// Read the configuration file again and apply it.
    Reload,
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
    if let Err(e) = ipc::send(
        &path,
        match command {
            Command::Toggle => ipc::Command::Toggle,
            Command::Show => ipc::Command::Show,
            Command::Hide => ipc::Command::Hide,
            Command::Reload => ipc::Command::Reload,
        },
    ) {
        log::error!("the launcher is not answering on {}: {e}", path.display());
        std::process::exit(2);
    }
}

/// The launcher itself: an engine, its window, and the state in between.
fn run() {
    env_logger::init();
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
