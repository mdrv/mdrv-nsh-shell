//! The bar's command socket: `mdrv-bar toggle` (or `show` / `hide` / `menu`
//! / `osk` / `emoji` / `control` / `top` / `bottom` / `left` / `right` /
//! `flip` / `reload`) writes one word to it, as `qs ipc call bar toggle` did
//! for the QuickShell bar, so a compositor key binding can drive the strip.
//! The engine thread awaits [`Commands`] (crate-private); a thread of its
//! own reads the socket, and the configuration's watcher hands what it
//! reads through the same queue.

use std::{
    collections::VecDeque,
    future::Future,
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll, Waker},
};

use crate::config::{self, Config};

/// A command read from the socket: the word it carries, and the command
/// line's subcommand of the same name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::Subcommand)]
pub enum Command {
    /// Show the strip when hidden, hide it when shown.
    Toggle,
    /// Show the strip.
    Show,
    /// Hide the strip.
    Hide,
    /// Open the menu of the tray's first item that has one, or close it.
    Menu,
    /// Show the on-screen keyboard, or hide it.
    Osk,
    /// Show the emoji picker of the first screen, or hide it.
    Emoji,
    /// Show the control card of the first screen, or hide it.
    Control,
    /// Move the strip to the top edge.
    Top,
    /// Move the strip to the bottom edge.
    Bottom,
    /// Move the strip to the left edge.
    Left,
    /// Move the strip to the right edge.
    Right,
    /// Move the strip to the edge across from the one it lies on.
    Flip,
    /// Read the configuration file again and apply it.
    Reload,
    /// Apply the settings' rules and, when `tsc` is here, the types.
    /// Never sent on the socket: the sender answers it itself.
    Check,
}

impl Command {
    /// The word the socket carries.
    pub fn as_word(self) -> &'static str {
        match self {
            Self::Toggle => "toggle",
            Self::Menu => "menu",
            Self::Osk => "osk",
            Self::Emoji => "emoji",
            Self::Control => "control",
            Self::Show => "show",
            Self::Hide => "hide",
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Left => "left",
            Self::Right => "right",
            Self::Flip => "flip",
            Self::Reload => "reload",
            Self::Check => "check",
        }
    }

    /// The command of `word`, when it is one.
    pub fn parse(word: &str) -> Option<Self> {
        let word = word.trim();
        [
            Self::Toggle,
            Self::Menu,
            Self::Osk,
            Self::Emoji,
            Self::Control,
            Self::Show,
            Self::Hide,
            Self::Top,
            Self::Bottom,
            Self::Left,
            Self::Right,
            Self::Flip,
            Self::Reload,
        ]
        .into_iter()
        .find(|command| command.as_word() == word)
    }
}

/// What the engine thread is handed: a command from the socket, or the
/// configuration as a reload read it.
#[derive(Debug)]
pub(crate) enum Item {
    /// A word from the socket.
    Word(Command),
    /// The settings a reload of the file found, or why it found none.
    Config(Result<Arc<Config>, Arc<config::Error>>),
}

impl From<Command> for Item {
    fn from(command: Command) -> Self {
        Self::Word(command)
    }
}

/// The socket's path: `mdrv-bar.sock` in the runtime directory, or none
/// when the machine has no runtime directory.
pub fn socket_path() -> Option<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
    Some(Path::new(&runtime).join("mdrv-bar.sock"))
}

/// Sends `command` to the bar listening at `path`.
pub fn send(path: &Path, command: Command) -> std::io::Result<()> {
    let mut stream = UnixStream::connect(path)?;
    stream.write_all(command.as_word().as_bytes())
}

/// What the reading thread hands the engine: the items it read, and the
/// engine's waker. The lock only ever covers a push and a take.
#[derive(Default)]
struct Queue {
    items: VecDeque<Item>,
    waker: Option<Waker>,
}

/// The reading end: a handle to await items on the engine thread, and for
/// the threads that read the configuration to hand their result in.
#[derive(Clone, Default)]
pub(crate) struct Commands {
    queue: Arc<Mutex<Queue>>,
}

impl Commands {
    /// Serves `path` on a thread until the process ends (the socket file
    /// goes with it). A socket file no bar answers on is replaced; one a
    /// running bar answers on is an error, as a second bar would steal
    /// its commands.
    pub(crate) fn listen(path: &Path) -> std::io::Result<Self> {
        if path.exists() && UnixStream::connect(path).is_ok() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AddrInUse,
                "another bar answers on this socket",
            ));
        }
        std::fs::remove_file(path).ok();
        let listener = UnixListener::bind(path)?;
        let path = path.to_owned();
        let commands = Self {
            queue: Arc::default(),
        };
        let queue = commands.queue.clone();
        std::thread::Builder::new()
            .name("mdrv-bar-ipc".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let Some(command) = read_command(stream) else {
                        continue;
                    };
                    deliver(&queue, Item::Word(command));
                }
                std::fs::remove_file(path).ok();
            })?;
        Ok(commands)
    }

    /// The next item, once one arrives.
    pub(crate) fn next(&self) -> impl Future<Output = Item> + '_ {
        Next {
            queue: self.queue.clone(),
        }
    }

    /// Hands `item` to the engine thread from another thread.
    pub(crate) fn deliver(&self, item: Item) {
        deliver(&self.queue, item);
    }
}

/// Pushes `item` and wakes the engine when it is waiting.
fn deliver(queue: &Arc<Mutex<Queue>>, item: Item) {
    let waker = {
        let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.items.push_back(item);
        queue.waker.take()
    };
    if let Some(waker) = waker {
        waker.wake();
    }
}

/// One connection carries one word.
fn read_command(mut stream: UnixStream) -> Option<Command> {
    let mut buffer = [0_u8; 32];
    let read = stream.read(&mut buffer).ok()?;
    Command::parse(std::str::from_utf8(&buffer[..read]).ok()?)
}

/// The future behind [`Commands::next`].
struct Next {
    queue: Arc<Mutex<Queue>>,
}

impl Future for Next {
    type Output = Item;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Item> {
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        match queue.items.pop_front() {
            Some(item) => Poll::Ready(item),
            None => {
                queue.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_a_command() {
        for word in [
            "toggle", "show", "hide", "menu", "osk", "top", "bottom", "left", "right", "flip",
            "reload",
        ] {
            assert_eq!(Command::parse(word), Command::parse(word.trim()),);
            assert!(Command::parse(word).is_some());
            assert_eq!(Command::parse(word).unwrap().as_word(), word);
        }
        assert_eq!(Command::parse("toggle\n"), Some(Command::Toggle));
        assert_eq!(Command::parse(" show "), Some(Command::Show));
        assert_eq!(Command::parse("reveal"), None);
        assert_eq!(Command::Hide.as_word(), "hide");
    }

    #[test]
    fn a_stale_socket_file_is_replaced_and_a_live_one_refuses() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("mdrv-bar.sock");
        std::fs::write(&path, b"").unwrap();
        let _commands = Commands::listen(&path).unwrap();
        send(&path, Command::Toggle).unwrap();
        assert!(matches!(
            Commands::listen(&path),
            Err(refused) if refused.kind() == std::io::ErrorKind::AddrInUse
        ));
    }
}
