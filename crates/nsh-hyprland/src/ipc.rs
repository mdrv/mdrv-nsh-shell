//! The two sockets of a Hyprland instance, spoken to directly.
//!
//! Both are in `$XDG_RUNTIME_DIR/hypr/<instance signature>/`:
//!
//! - `.socket.sock` answers requests: what `hyprctl` sends, one connection
//!   per request, the whole answer before the compositor hangs up. A `j/`
//!   in front asks for JSON.
//! - `.socket2.sock` streams events to every client connected, one per
//!   line as `name>>data`.
//!
//! No protocol crate sits between: both are small text protocols, and
//! [`request`] and [`EventStream`] are all there is to them.

use std::env::var_os;
use std::ffi::OsStr;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::{Error, Event};

/// How long a request waits for the compositor's answer. The compositor
/// answers on its main loop, so a busy one is slow, a dead one is silent.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// How long the event reader waits between looks at whether it should stop.
const EVENT_WAIT: Duration = Duration::from_millis(250);

/// How long the event reader gives the rest of a burst to arrive: what
/// the compositor writes together is handled as one.
const EVENT_DRAIN: Duration = Duration::from_millis(4);

/// Where an instance keeps its two sockets.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Sockets {
    /// `.socket.sock`: answers requests.
    pub requests: PathBuf,
    /// `.socket2.sock`: streams events.
    pub events: PathBuf,
}

impl Sockets {
    /// The instance that started this process, as `HYPRLAND_INSTANCE_SIGNATURE`
    /// names it (as `hyprctl` finds it: a path is the instance's directory
    /// itself).
    pub fn from_env() -> Result<Self, Error> {
        let signature = var_os("HYPRLAND_INSTANCE_SIGNATURE").ok_or(Error::NoInstance)?;
        let signature = Path::new(&signature);
        if signature.is_absolute() {
            return Ok(Self::in_dir(signature));
        }
        let runtime = var_os("XDG_RUNTIME_DIR").ok_or(Error::NoRuntimeDir)?;
        Self::in_runtime(Path::new(&runtime), signature.as_os_str())
    }

    /// The instance `signature` under `runtime_dir`, where the compositor
    /// keeps them: `runtime_dir/hypr/<signature>`.
    pub fn in_runtime(runtime_dir: &Path, signature: &OsStr) -> Result<Self, Error> {
        if signature.is_empty() {
            return Err(Error::NoInstance);
        }
        Ok(Self::in_dir(runtime_dir.join("hypr").join(signature)))
    }

    /// The sockets in `dir`.
    pub fn in_dir(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        Self {
            requests: dir.join(".socket.sock"),
            events: dir.join(".socket2.sock"),
        }
    }

    /// Whether an instance is there, both sockets in place.
    pub fn exists(&self) -> bool {
        self.requests.exists() && self.events.exists()
    }
}

/// Asks `command`, in `hyprctl`'s words (`j/workspaces`,
/// `dispatch workspace 3`, `keyword general:gaps_out 20`), and gives the
/// whole answer: JSON for a `j/` request, `ok` or the compositor's reason
/// otherwise. It blocks for as long as the answer takes: call it off the
/// engine thread.
pub fn request(sockets: &Sockets, command: &str) -> Result<String, Error> {
    if command.is_empty() || command.contains(['\n', '\r', '\0']) {
        return Err(Error::BadRequest {
            command: command.to_owned(),
        });
    }
    let mut stream = UnixStream::connect(&sockets.requests).map_err(|source| Error::Connect {
        path: sockets.requests.clone(),
        source,
    })?;
    stream.set_read_timeout(Some(REQUEST_TIMEOUT))?;
    stream.set_write_timeout(Some(REQUEST_TIMEOUT))?;
    stream.write_all(command.as_bytes())?;
    let mut answer = Vec::new();
    match BufReader::new(stream).read_to_end(&mut answer) {
        Ok(_) => {}
        Err(error) if timed_out(&error) => {
            return Err(Error::Timeout {
                command: command.to_owned(),
                timeout: REQUEST_TIMEOUT,
            });
        }
        Err(error) => return Err(error.into()),
    }
    Ok(String::from_utf8_lossy(&answer).into_owned())
}

/// Asks the JSON request `command` (written without its `j/`) and decodes
/// its answer.
pub fn request_json<T: serde::de::DeserializeOwned>(
    sockets: &Sockets,
    command: &str,
) -> Result<T, Error> {
    let answer = request(sockets, &format!("j/{command}"))?;
    serde_json::from_str(&answer).map_err(|source| Error::BadJson {
        command: command.to_owned(),
        source,
    })
}

fn timed_out(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

/// The compositor's event socket, read a burst at a time.
pub struct EventStream {
    reader: BufReader<UnixStream>,
    control: UnixStream,
    line: String,
    closed: bool,
}

impl EventStream {
    /// Connects to the instance's event socket.
    pub fn connect(sockets: &Sockets) -> Result<Self, Error> {
        let control = UnixStream::connect(&sockets.events).map_err(|source| Error::Connect {
            path: sockets.events.clone(),
            source,
        })?;
        control.set_read_timeout(Some(EVENT_WAIT))?;
        let reader = BufReader::new(control.try_clone()?);
        Ok(Self {
            reader,
            control,
            line: String::new(),
            closed: false,
        })
    }

    /// Waits for events and gives every line the socket holds once the
    /// first is in, in order. `Ok(None)` once `stopped` says so; an error
    /// means the compositor is gone and the stream has to be made again
    /// (after the events before it were given).
    pub fn next_batch(&mut self, stopped: &dyn Fn() -> bool) -> Result<Option<Vec<Event>>, Error> {
        let mut events = Vec::new();
        loop {
            if self.closed {
                return Err(Error::Closed);
            }
            self.line.clear();
            match self.reader.read_line(&mut self.line) {
                Ok(0) => {
                    self.closed = true;
                    return Err(Error::Closed);
                }
                Ok(_) => {
                    if let Some(event) = Event::parse(&self.line) {
                        events.push(event);
                    }
                    if events.is_empty() {
                        continue;
                    }
                    self.control.set_read_timeout(Some(EVENT_DRAIN))?;
                    self.drain(&mut events);
                    self.control.set_read_timeout(Some(EVENT_WAIT))?;
                    return Ok(Some(events));
                }
                Err(error) if timed_out(&error) => {
                    if stopped() {
                        return Ok(None);
                    }
                }
                Err(error) => return Err(error.into()),
            }
        }
    }

    /// Reads what follows right away, with the short timeout [`Self::next_batch`]
    /// set; a compositor hanging up ends the stream after this batch.
    fn drain(&mut self, events: &mut Vec<Event>) {
        loop {
            self.line.clear();
            match self.reader.read_line(&mut self.line) {
                Ok(0) => {
                    self.closed = true;
                    return;
                }
                Ok(_) => {
                    if let Some(event) = Event::parse(&self.line) {
                        events.push(event);
                    }
                }
                Err(_) => return,
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;
    use std::os::unix::net::UnixListener;
    use std::path::Path;
    use std::thread;
    use std::time::Instant;

    use super::*;

    /// A compositor for tests: the two sockets in a temporary directory,
    /// `answer` answering each request.
    pub(crate) struct Compositor {
        dir: tempfile::TempDir,
        pub(crate) sockets: Sockets,
        requests: UnixListener,
        events: UnixListener,
        clients: Vec<UnixStream>,
    }

    impl Compositor {
        pub(crate) fn start(answer: impl Fn(&str) -> String + Send + 'static) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let sockets = Sockets::in_dir(dir.path());
            let requests = UnixListener::bind(&sockets.requests).unwrap();
            let events = UnixListener::bind(&sockets.events).unwrap();
            events.set_nonblocking(true).unwrap();
            let compositor = Self {
                dir,
                sockets,
                requests,
                events,
                clients: Vec::new(),
            };
            compositor.serve(answer);
            compositor
        }

        /// Hangs up on every event client and listens again at the same
        /// paths, as a compositor restarting does.
        pub(crate) fn restart(&mut self, answer: impl Fn(&str) -> String + Send + 'static) {
            self.hang_up();
            self.clients.clear();
            let _ = std::fs::remove_file(&self.sockets.requests);
            let _ = std::fs::remove_file(&self.sockets.events);
            self.requests = UnixListener::bind(&self.sockets.requests).unwrap();
            self.events = UnixListener::bind(&self.sockets.events).unwrap();
            self.events.set_nonblocking(true).unwrap();
            self.serve(answer);
        }

        fn serve(&self, answer: impl Fn(&str) -> String + Send + 'static) {
            let requests = self.requests.try_clone().unwrap();
            thread::spawn(move || {
                for mut stream in requests.incoming().flatten() {
                    // As the compositor reads a request: once, however
                    // much of it came.
                    let mut buffer = [0; 1024];
                    if let Ok(size) = stream.read(&mut buffer) {
                        let command = String::from_utf8_lossy(&buffer[..size]).into_owned();
                        let _ = stream.write_all(answer(&command).as_bytes());
                    }
                }
            });
        }

        /// Writes `lines` to every event client connected.
        pub(crate) fn emit(&mut self, lines: &str) {
            while let Ok((client, _)) = self.events.accept() {
                self.clients.push(client);
            }
            for client in &mut self.clients {
                let _ = client.write_all(lines.as_bytes());
            }
        }

        /// Hangs up on every event client, as a compositor stopping does.
        pub(crate) fn hang_up(&self) {
            for client in &self.clients {
                let _ = client.shutdown(std::net::Shutdown::Both);
            }
        }

        /// The directory the sockets are in.
        pub(crate) fn dir(&self) -> &Path {
            self.dir.path()
        }

        /// Whether every event client hung up, as one does when it stops
        /// reading.
        pub(crate) fn event_clients_closed(&mut self) -> bool {
            self.emit("");
            let mut byte = [0];
            self.clients.iter_mut().all(|client| {
                client.set_nonblocking(true).is_ok() && matches!(client.read(&mut byte), Ok(0))
            })
        }
    }

    fn canned(command: &str) -> String {
        match command {
            "j/workspaces" => r#"[{"id": 1, "name": "1"}]"#.into(),
            "dispatch workspace 2" => "ok".into(),
            _ => "no such command".into(),
        }
    }

    #[test]
    fn a_request_is_one_connection_and_the_whole_answer() {
        let compositor = Compositor::start(canned);
        assert!(compositor.sockets.exists());
        assert_eq!(
            request(&compositor.sockets, "j/workspaces").unwrap(),
            r#"[{"id": 1, "name": "1"}]"#
        );
        let workspaces: Vec<crate::Workspace> =
            request_json(&compositor.sockets, "workspaces").unwrap();
        assert_eq!(workspaces[0].id, 1);
        assert_eq!(
            request(&compositor.sockets, "dispatch workspace 2").unwrap(),
            "ok"
        );
        assert_eq!(
            request(&compositor.sockets, "splash").unwrap(),
            "no such command"
        );
        assert_eq!(
            request(&compositor.sockets, "two\nlines")
                .unwrap_err()
                .code(),
            "bad-request"
        );
        let error = request_json::<crate::Monitor>(&compositor.sockets, "splash").unwrap_err();
        assert_eq!(error.code(), "bad-json");
        assert!(error.to_string().contains("splash"));
    }

    #[test]
    fn a_missing_instance_is_a_connect_error() {
        let dir = tempfile::tempdir().unwrap();
        let sockets = Sockets::in_dir(dir.path());
        assert!(!sockets.exists());
        assert_eq!(
            request(&sockets, "j/monitors").unwrap_err().code(),
            "connect"
        );
    }

    #[test]
    fn a_burst_is_one_batch_and_a_closed_compositor_ends_the_stream() {
        let mut compositor = Compositor::start(canned);
        let mut stream = EventStream::connect(&compositor.sockets).unwrap();
        compositor.emit("workspacev2>>2,web\nactivewindow>>kitty,a, b\n");
        let never = || false;
        assert_eq!(
            stream.next_batch(&never).unwrap(),
            Some(vec![
                Event::new("workspacev2", "2,web"),
                Event::new("activewindow", "kitty,a, b"),
            ])
        );
        // A line without data is an event; one without `>>` is not.
        compositor.emit("submap>>\nnoise\nsubmap>>resize\n");
        assert_eq!(
            stream.next_batch(&never).unwrap(),
            Some(vec![
                Event::new("submap", ""),
                Event::new("submap", "resize")
            ])
        );
        compositor.emit("openwindow>>0x1,2,kitty,hi\n");
        assert_eq!(
            stream.next_batch(&never).unwrap(),
            Some(vec![Event::new("openwindow", "0x1,2,kitty,hi")])
        );
        compositor.emit("submap>>resize\n");
        thread::sleep(Duration::from_millis(20));
        compositor.hang_up();
        assert_eq!(
            stream.next_batch(&never).unwrap(),
            Some(vec![Event::new("submap", "resize")]),
            "the events before the compositor hung up are still given"
        );
        assert!(matches!(stream.next_batch(&never), Err(Error::Closed)));
        assert!(matches!(stream.next_batch(&never), Err(Error::Closed)));
    }

    #[test]
    fn a_stopped_reader_gives_up_within_a_wait() {
        let compositor = Compositor::start(canned);
        let mut stream = EventStream::connect(&compositor.sockets).unwrap();
        let started = Instant::now();
        let stopped = || started.elapsed() > Duration::from_millis(300);
        assert_eq!(stream.next_batch(&stopped).unwrap(), None);
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn an_instance_is_found_under_the_runtime_dir_or_by_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let sockets = Sockets::in_runtime(dir.path(), OsStr::new("hyprland-abc.lock")).unwrap();
        assert_eq!(
            sockets,
            Sockets::in_dir(dir.path().join("hypr").join("hyprland-abc.lock"))
        );
        // The compositor makes its directory; nothing is there before it.
        assert!(!sockets.exists());
        std::fs::create_dir_all(dir.path().join("hypr").join("hyprland-abc.lock")).unwrap();
        assert!(!sockets.exists());
        let _listener = UnixListener::bind(&sockets.requests).unwrap();
        let _listener = UnixListener::bind(&sockets.events).unwrap();
        assert!(sockets.exists());
        assert!(matches!(
            Sockets::in_runtime(dir.path(), OsStr::new("")),
            Err(Error::NoInstance)
        ));
    }
}
