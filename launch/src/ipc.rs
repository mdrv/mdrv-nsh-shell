//! The command socket: the words `mdrv-launch toggle` (and friends) send
//! a running launcher, read on a thread and handed to the engine. The
//! shape is the bar's (`bar::ipc`), so the two stay habits apart only in
//! their socket's name and their words.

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

use crate::config;

/// What one can ask a running launcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Open it when it is closed, close it when it is open.
    Toggle,
    /// Open it.
    Show,
    /// Close it.
    Hide,
    /// Read the configuration file again and apply it.
    Reload,
}

impl Command {
    /// The word the CLI spells and the socket carries.
    pub fn as_word(self) -> &'static str {
        match self {
            Self::Toggle => "toggle",
            Self::Show => "show",
            Self::Hide => "hide",
            Self::Reload => "reload",
        }
    }

    /// The command `word` spells, trimmed of what a shell may add.
    pub fn parse(word: &str) -> Option<Self> {
        let word = word.trim();
        [Self::Toggle, Self::Show, Self::Hide, Self::Reload]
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
    Config(Result<Arc<config::Config>, Arc<config::Error>>),
}

impl From<Command> for Item {
    fn from(command: Command) -> Self {
        Self::Word(command)
    }
}

/// The socket's path: `mdrv-launch.sock` in the runtime directory, or
/// none when the machine has no runtime directory.
pub fn socket_path() -> Option<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
    Some(Path::new(&runtime).join("mdrv-launch.sock"))
}

/// Sends `command` to the launcher listening at `path`.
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
    /// goes with it). A socket file no launcher answers on is replaced;
    /// one a running launcher answers on is an error, as a second
    /// launcher would steal its commands.
    pub(crate) fn listen(path: &Path) -> std::io::Result<Self> {
        if path.exists() && UnixStream::connect(path).is_ok() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AddrInUse,
                "another launcher answers on this socket",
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
            .name("mdrv-launch-ipc".into())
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
        for word in ["toggle", "show", "hide", "reload"] {
            assert_eq!(Command::parse(word), Command::parse(word.trim()));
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
        let path = dir.path().join("mdrv-launch.sock");
        std::fs::write(&path, b"").unwrap();
        let _commands = Commands::listen(&path).unwrap();
        send(&path, Command::Toggle).unwrap();
        assert!(matches!(
            Commands::listen(&path),
            Err(refused) if refused.kind() == std::io::ErrorKind::AddrInUse
        ));
    }
}
