//! The bar's command socket: `mdrv-bar toggle` (or `show` / `hide` / `menu` / `osk`) writes
//! one word to it, as `qs ipc call bar toggle` did for the QuickShell bar,
//! so a compositor key binding can hide and show the strip. The engine
//! thread awaits [`Commands`] (crate-private); a thread of its own reads the socket.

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

/// A command read from the socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Show it when hidden, hide it when shown.
    Toggle,
    /// Show it.
    Show,
    /// Hide it.
    Hide,
    /// Open the menu of the tray's first item that has one, or close it.
    Menu,
    /// Show the on-screen keyboard, or hide it.
    Osk,
}

impl Command {
    /// The word the socket carries.
    pub fn as_word(self) -> &'static str {
        match self {
            Self::Toggle => "toggle",
            Self::Menu => "menu",
            Self::Osk => "osk",
            Self::Show => "show",
            Self::Hide => "hide",
        }
    }

    /// The command of `word`, when it is one.
    pub fn parse(word: &str) -> Option<Self> {
        match word.trim() {
            "toggle" => Some(Self::Toggle),
            "menu" => Some(Self::Menu),
            "osk" => Some(Self::Osk),
            "show" => Some(Self::Show),
            "hide" => Some(Self::Hide),
            _ => None,
        }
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

/// What the reading thread hands the engine: the words it read, and the
/// engine's waker. The lock only ever covers a push and a take.
#[derive(Default)]
struct Queue {
    commands: VecDeque<Command>,
    waker: Option<Waker>,
}

/// The reading end: a handle to await commands on the engine thread.
#[derive(Clone)]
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
                    let waker = {
                        let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
                        queue.commands.push_back(command);
                        queue.waker.take()
                    };
                    if let Some(waker) = waker {
                        waker.wake();
                    }
                }
                std::fs::remove_file(path).ok();
            })?;
        Ok(commands)
    }

    /// The next command, once one arrives.
    pub(crate) fn next(&self) -> impl Future<Output = Command> + '_ {
        Next {
            queue: self.queue.clone(),
        }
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
    type Output = Command;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Command> {
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        match queue.commands.pop_front() {
            Some(command) => Poll::Ready(command),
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
        assert_eq!(Command::parse("toggle\n"), Some(Command::Toggle));
        assert_eq!(Command::parse(" show "), Some(Command::Show));
        assert_eq!(Command::parse("hide"), Some(Command::Hide));
        assert_eq!(Command::parse("osk"), Some(Command::Osk));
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
