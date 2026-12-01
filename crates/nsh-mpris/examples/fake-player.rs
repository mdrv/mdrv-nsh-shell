//! A player on the session bus, to try an app's media controls by hand:
//! `cargo run --features testing --example fake-player -- <name>`, then
//! `playerctl -p <name> play-pause` and watch the app follow.

fn main() {
    let name = std::env::args().nth(1).unwrap_or_else(|| "fake".to_owned());
    // The player is on the bus for as long as this lives, until the
    // process ends.
    let _player = match nsh_mpris::testing::FakePlayer::session(&name) {
        Ok(player) => player,
        Err(error) => {
            eprintln!("fake-player: {error}");
            std::process::exit(1);
        }
    };
    println!("fake-player: org.mpris.MediaPlayer2.{name} is on the session bus");
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}
