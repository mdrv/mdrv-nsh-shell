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

/// A word from the socket: a command, and the source it names when it
/// does (`show windows`, `toggle wallpaper`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    /// The command.
    pub command: Command,
    /// The source to show, when the word names one.
    pub source: Option<String>,
}

impl Word {
    /// The word `text` spells, trimmed of what a shell may add: the
    /// command, and what follows it the source's name.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (command, source) = match text.split_once(char::is_whitespace) {
            Some((command, source)) => (command, Some(source.trim())),
            None => (text, None),
        };
        Some(Self {
            command: Command::parse(command)?,
            source: source
                .filter(|source| !source.is_empty())
                .map(str::to_owned),
        })
    }

    /// The text the CLI sends and the socket carries.
    pub fn as_text(&self) -> String {
        match &self.source {
            Some(source) => format!("{} {source}", self.command.as_word()),
            None => self.command.as_word().to_owned(),
        }
    }
}

impl From<Command> for Word {
    fn from(command: Command) -> Self {
        Self {
            command,
            source: None,
        }
    }
}

/// What the engine thread is handed: a word from the socket, or the
/// configuration as a reload read it.
#[derive(Debug)]
pub(crate) enum Item {
    /// A word from the socket.
    Word(Word),
    /// A dmenu's ask: the lines a pipe handed `mdrv-launch dmenu`, the
    /// prompt over them, and the stream their pick is answered on.
    Dmenu {
        prompt: String,
        lines: Vec<String>,
        reply: UnixStream,
    },
    /// The settings a reload of the file found, or why it found none.
    Config(Result<Arc<config::Config>, Arc<config::Error>>),
}

impl From<Command> for Item {
    fn from(command: Command) -> Self {
        Self::Word(command.into())
    }
}

/// The socket's path: `mdrv-launch.sock` in the runtime directory, or
/// none when the machine has no runtime directory.
pub fn socket_path() -> Option<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
    Some(Path::new(&runtime).join("mdrv-launch.sock"))
}

/// Sends `word` to the launcher listening at `path`.
pub fn send(path: &Path, word: impl Into<Word>) -> std::io::Result<()> {
    let word = word.into();
    let mut stream = UnixStream::connect(path)?;
    stream.write_all(word.as_text().as_bytes())
}

/// Asks the launcher at `path` to choose one of `lines`, `prompt` shown
/// over them, and blocks until a row is picked or the box is put away:
/// the picked line, or none when nothing was.
pub fn ask(path: &Path, prompt: Option<&str>, lines: &[String]) -> std::io::Result<Option<String>> {
    let mut stream = UnixStream::connect(path)?;
    let mut text = String::from("dmenu");
    if let Some(prompt) = prompt {
        text.push(' ');
        text.push_str(prompt.replace('\n', " ").trim());
    }
    text.push('\n');
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    stream.write_all(text.as_bytes())?;
    // The ask is whole; the same stream carries the answer back.
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer)?;
    // A picked line ends in its newline; nothing at all is a dismissal.
    Ok(answer.strip_suffix('\n').map(str::to_owned))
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
                    let Some(item) = read_item(stream) else {
                        continue;
                    };
                    deliver(&queue, item);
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

/// The most a dmenu's ask may carry: a mebi of lines, and no more.
const MAX: usize = 1 << 20;

/// What one connection asks, read to the stream's end (a word is tiny;
/// a dmenu's lines are as long as the pipe made them): a word, or a
/// dmenu's ask. An ask past [`MAX`] is refused whole.
fn read_item(stream: UnixStream) -> Option<Item> {
    let mut text = String::new();
    let read = stream.try_clone().ok()?;
    read.take(MAX as u64 + 1).read_to_string(&mut text).ok()?;
    if text.len() > MAX {
        return None;
    }
    if !text.contains('\n') {
        return Word::parse(&text).map(Item::Word);
    }
    dmenu_item(text, stream)
}

/// The dmenu ask `text` spells: `dmenu` and an optional prompt on the
/// first line, the lines to choose from after it, one each. Anything
/// else is no ask.
fn dmenu_item(text: String, reply: UnixStream) -> Option<Item> {
    let (head, body) = text.split_once('\n')?;
    let (word, prompt) = head.split_once(char::is_whitespace).unwrap_or((head, ""));
    if word.trim() != "dmenu" {
        return None;
    }
    let lines: Vec<String> = body.lines().map(str::to_owned).collect();
    if lines.is_empty() {
        return None;
    }
    Some(Item::Dmenu {
        prompt: prompt.trim().to_owned(),
        lines,
        reply,
    })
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
    fn a_word_names_a_source_after_the_command() {
        let word = Word::parse("show windows").unwrap();
        assert_eq!(
            word,
            Word {
                command: Command::Show,
                source: Some("windows".to_owned())
            }
        );
        assert_eq!(word.as_text(), "show windows");
        assert_eq!(
            Word::parse("  toggle  wallpaper \n").unwrap().as_text(),
            "toggle wallpaper"
        );
        assert_eq!(Word::parse("toggle").unwrap(), Word::from(Command::Toggle));
        assert_eq!(
            Word::parse("toggle  ").unwrap().as_text(),
            "toggle",
            "a blank source is none"
        );
        assert_eq!(
            Word::parse("show"),
            Some(Word {
                command: Command::Show,
                source: None
            }),
            "a command needs no source"
        );
        assert_eq!(Word::parse("windows"), None, "a source without a command");
    }

    #[test]
    fn a_stale_socket_file_is_replaced_and_a_live_one_refuses() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("mdrv-launch.sock");
        std::fs::write(&path, b"").unwrap();
        let commands = Commands::listen(&path).unwrap();
        send(&path, Word::parse("show windows").unwrap()).unwrap();
        send(&path, Command::Toggle).unwrap();
        // Both reach the engine's queue whole, a source's name with its
        // command, in the order they came.
        assert!(matches!(
            heard(&commands),
            Item::Word(word) if word.as_text() == "show windows"
        ));
        assert!(matches!(
            heard(&commands),
            Item::Word(word) if word.as_text() == "toggle"
        ));
        assert!(matches!(
            Commands::listen(&path),
            Err(refused) if refused.kind() == std::io::ErrorKind::AddrInUse
        ));
    }

    #[test]
    fn a_dmenu_ask_carries_its_prompt_its_lines_and_its_reply() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("mdrv-launch.sock");
        let commands = Commands::listen(&path).unwrap();
        let mut stream = UnixStream::connect(&path).unwrap();
        stream.write_all(b"dmenu go\none\ntwo words\n").unwrap();
        stream.shutdown(std::net::Shutdown::Write).unwrap();
        match heard(&commands) {
            Item::Dmenu {
                prompt,
                lines,
                mut reply,
            } => {
                assert_eq!(prompt, "go");
                assert_eq!(
                    lines,
                    [String::from("one"), String::from("two words")],
                    "the lines whole, the header line no row"
                );
                // The same stream answers: the asker reads the pick.
                reply.write_all(b"two words\n").unwrap();
                // Dropped before the read: the read waits for the
                // stream's end, and the stream's end is this drop.
                drop(reply);
                let mut answer = String::new();
                stream.read_to_string(&mut answer).unwrap();
                assert_eq!(answer, "two words\n");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_ask_that_is_no_dmenu_or_carries_no_lines_is_refused() {
        let (mine, _theirs) = UnixStream::pair().unwrap();
        assert!(dmenu_item("toggle\none\n".to_owned(), mine.try_clone().unwrap()).is_none());
        assert!(dmenu_item("dmenu\n".to_owned(), mine.try_clone().unwrap()).is_none());
        assert!(dmenu_item("dmenu go".to_owned(), mine).is_none());
    }

    /// The next item the socket's reader hands the queue, once it has
    /// had it.
    fn heard(commands: &Commands) -> Item {
        let started = std::time::Instant::now();
        loop {
            let mut cx = Context::from_waker(std::task::Waker::noop());
            if let Poll::Ready(item) = std::pin::pin!(commands.next()).poll(&mut cx) {
                return item;
            }
            assert!(
                started.elapsed() < std::time::Duration::from_secs(5),
                "the word never arrived"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}
