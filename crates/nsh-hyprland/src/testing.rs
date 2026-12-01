//! A compositor for tests and for the apps that use this module (feature
//! `testing`): Hyprland's two sockets in a temporary directory, each
//! request answered by a function, events written on demand.

use std::{
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::Path,
    sync::{Arc, Mutex},
    thread,
};

use crate::ipc::Sockets;

/// A compositor's `j/monitors`: two, the first focused.
pub const MONITORS: &str = r#"[
        {"id": 0, "name": "eDP-1", "focused": true, "width": 1920, "height": 1080, "scale": 1,
         "activeWorkspace": {"id": 1, "name": "1"}},
        {"id": 1, "name": "DP-1", "focused": false, "width": 3840, "height": 2160, "scale": 1.5,
         "activeWorkspace": {"id": 2, "name": "2"}}
    ]"#;

/// A compositor's `j/workspaces`: one per monitor and a special one.
pub const WORKSPACES: &str = r#"[
        {"id": 1, "name": "1", "monitor": "eDP-1", "monitorID": 0, "windows": 1},
        {"id": 2, "name": "2", "monitor": "DP-1", "monitorID": 1, "windows": 0},
        {"id": -99, "name": "special:notes", "type": "special", "monitor": "", "monitorID": -1}
    ]"#;

/// A compositor's `j/clients`: one per workspace, and one unmapped.
pub const CLIENTS: &str = r#"[
        {"address": "0x1", "mapped": true, "class": "kitty", "title": "one",
         "workspace": {"id": 1, "name": "1"}, "monitor": 0},
        {"address": "0x2", "mapped": true, "class": "firefox", "title": "two",
         "workspace": {"id": 2, "name": "2"}, "monitor": 1},
        {"address": "0x3", "mapped": false, "class": "kitty", "title": "unmapped",
         "workspace": {"id": -1, "name": ""}, "monitor": 0}
    ]"#;

/// A compositor's `j/activeworkspace`.
pub const ACTIVE_WORKSPACE: &str = r#"{"id": 1, "name": "1", "monitor": "eDP-1"}"#;

/// A compositor's `j/activewindow`.
pub const ACTIVE_WINDOW: &str = r#"{"address": "0x1", "mapped": true, "class": "kitty",
        "title": "one", "workspace": {"id": 1, "name": "1"}, "monitor": 0}"#;

/// The answers of the fixtures above to the requests a tracker makes, and
/// `ok` to a dispatcher: what [`Compositor::start`] takes as it is.
pub fn fixture(command: &str) -> String {
    match command {
        "j/monitors" => MONITORS,
        "j/workspaces" => WORKSPACES,
        "j/clients" => CLIENTS,
        "j/activeworkspace" => ACTIVE_WORKSPACE,
        "j/activewindow" => ACTIVE_WINDOW,
        command if command.starts_with("dispatch ") => "ok",
        _ => "no such command",
    }
    .to_owned()
}

/// A compositor: the two sockets in a temporary directory, `answer`
/// answering each request, every request kept in [`Compositor::asked`].
pub struct Compositor {
    dir: tempfile::TempDir,
    /// Where the compositor listens.
    pub sockets: Sockets,
    requests: UnixListener,
    events: UnixListener,
    clients: Vec<UnixStream>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Compositor {
    /// Starts one answering with `answer`.
    pub fn start(answer: impl Fn(&str) -> String + Send + 'static) -> Self {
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
            asked: Arc::default(),
        };
        compositor.serve(answer);
        compositor
    }

    /// Hangs up on every event client and listens again at the same
    /// paths, as a compositor restarting does.
    pub fn restart(&mut self, answer: impl Fn(&str) -> String + Send + 'static) {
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
        let asked = self.asked.clone();
        thread::spawn(move || {
            for mut stream in requests.incoming().flatten() {
                // As the compositor reads a request: once, however
                // much of it came.
                let mut buffer = [0; 1024];
                if let Ok(size) = stream.read(&mut buffer) {
                    let command = String::from_utf8_lossy(&buffer[..size]).into_owned();
                    asked
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(command.clone());
                    let _ = stream.write_all(answer(&command).as_bytes());
                }
            }
        });
    }

    /// Every request so far, in order.
    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Forgets every request ([`Compositor::asked`] starts over).
    pub fn forget(&self) {
        self.asked.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// Writes `lines` to every event client connected.
    pub fn emit(&mut self, lines: &str) {
        while let Ok((client, _)) = self.events.accept() {
            self.clients.push(client);
        }
        for client in &mut self.clients {
            let _ = client.write_all(lines.as_bytes());
        }
    }

    /// Hangs up on every event client, as a compositor stopping does.
    pub fn hang_up(&self) {
        for client in &self.clients {
            let _ = client.shutdown(std::net::Shutdown::Both);
        }
    }

    /// The directory the sockets are in.
    pub fn dir(&self) -> &Path {
        self.dir.path()
    }

    /// Whether every event client hung up, as one does when it stops
    /// reading.
    pub fn event_clients_closed(&mut self) -> bool {
        self.emit("");
        let mut byte = [0];
        self.clients.iter_mut().all(|client| {
            client.set_nonblocking(true).is_ok() && matches!(client.read(&mut byte), Ok(0))
        })
    }
}
