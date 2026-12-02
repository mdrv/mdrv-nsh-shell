//! Connect the keyboard to the compositor and say whether it took the keymap.
//!
//! ```sh
//! cargo run -p nsh-osk --example connect
//! ```
//!
//! Nothing is typed: the keyboard only introduces itself.

use std::time::Duration;

use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_osk::Osk;
use nsh_testing::Headless;

#[component]
fn Probe() -> impl IntoElement {
    match Osk::connect() {
        Ok(keyboard) => {
            let connected = keyboard.connected();
            view().child(text(move || format!("connected: {}", connected.get())))
        }
        Err(error) => {
            eprintln!("osk: {error}");
            view().child(text("no keyboard"))
        }
    }
}

fn main() {
    let mut app =
        Headless::start(EngineConfig::new(nsh_testing::windowed_root::<Probe>())).unwrap();
    app.first_render().unwrap();
    for _ in 0..50 {
        let _ = app.wait(Duration::from_millis(100));
        if app.shows("connected: true") || app.shows("no keyboard") {
            break;
        }
    }
    println!("connected: {}", app.shows("connected: true"));
}
