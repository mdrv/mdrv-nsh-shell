//! logind's session words: the machine's power, asked over the system
//! bus. Each act runs on a thread of its own, so an asker's thread
//! never waits for the answer a reboot makes moot.

use std::thread;

/// Asks logind for one of its words: `poweroff`, `reboot` or
/// `suspend`, on the system bus, not interactively (the seat's own
/// user asks). Fails quietly with a word: a power ask that is refused
/// has no UI to answer to.
pub fn act(word: &str) {
    let word = word.to_owned();
    let name = format!("nsh-dbus-{word}");
    let again = name.clone();
    thread::Builder::new()
        .name(name)
        .spawn(move || {
            let ask = async {
                let bus = zbus::Connection::system().await?;
                bus.call_method(
                    Some("org.freedesktop.login1"),
                    "/org/freedesktop/login1",
                    Some("org.freedesktop.login1.Manager"),
                    cap(&word),
                    &(false,),
                )
                .await
            };
            if let Err(error) = async_io::block_on(ask) {
                log::warn!("the machine's {word} was not heard: {error}");
            }
        })
        .map(|_| ())
        .unwrap_or_else(|_| log::warn!("{again} could not be asked"));
}

/// logind's method for a word.
fn cap(word: &str) -> &'static str {
    match word {
        "poweroff" => "PowerOff",
        "reboot" => "Reboot",
        "suspend" => "Suspend",
        other => {
            log::warn!("{other} is not a word logind answers");
            "PowerOff"
        }
    }
}
