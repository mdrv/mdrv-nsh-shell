//! Runs the bar on the machine's native backend (`cargo run`), or with a
//! command (`toggle`, `show`, `hide`) sends it to the bar already running.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    let mut words = std::env::args().skip(1);
    match (words.next(), words.next()) {
        (None, _) => run(),
        (Some(word), None) => send(&word),
        (Some(_), Some(_)) => usage(),
    }
}

#[cfg(target_os = "linux")]
fn run() -> std::process::ExitCode {
    use std::process::Termination;

    env_logger::init();
    nsh_platform_linux::run_app(
        nsh_platform_linux::AppSource::Rust(nsh_platform_linux::Root::of::<mdrv_bar::Bar>()),
        nsh_platform_linux::AppOptions {
            app_id: "dev.mdrv.bar".to_owned(),
            title: "Bar".to_owned(),
            size: (480, 320),
            ..Default::default()
        },
    )
    .report()
}

#[cfg(target_os = "linux")]
fn send(word: &str) -> std::process::ExitCode {
    let command = match word {
        "toggle" => mdrv_bar::ipc::Command::Toggle,
        "show" => mdrv_bar::ipc::Command::Show,
        "hide" => mdrv_bar::ipc::Command::Hide,
        _ => return usage(),
    };
    let Some(path) = mdrv_bar::ipc::socket_path() else {
        return std::process::ExitCode::FAILURE;
    };
    match mdrv_bar::ipc::send(&path, command) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mdrv-bar: no bar answers on {}: {e}", path.display());
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(target_os = "linux")]
fn usage() -> std::process::ExitCode {
    eprintln!("usage: mdrv-bar [toggle | show | hide]");
    std::process::ExitCode::from(2)
}

#[cfg(not(target_os = "linux"))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::SUCCESS
}
