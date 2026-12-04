//! The listener's thread: what the sinks say reaches the engine as
//! answers.

use std::future::Future;
use std::io::{BufRead, BufReader, Read};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::process::CommandExt;
use std::pin::Pin;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use nsh_dbus::Error;
use nsh_service::Sender;

use crate::decode::sinks;
use crate::model::Sinks;

/// One connection's work, on the listener's thread.
pub type Listen<'a> = Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>>;

/// The quiet a storm of events gets before one answer covers it, and the
/// longest an answer waits for that quiet.
const QUIET: Duration = Duration::from_millis(50);
const HELD: Duration = Duration::from_millis(500);

/// The listener: `pactl subscribe` tells when the sinks move, `pactl
/// list` is asked for their shapes, and the default sink's name comes
/// with them. A subscribe that ends, or an answer that does not read,
/// ends the connection for the wait to double.
pub fn listen<'a>(
    _address: Option<&'a str>,
    sender: &'a Sender<Sinks>,
    stopped: &'a (dyn Fn() -> bool + Sync),
) -> Listen<'a> {
    Box::pin(listen_work(sender, stopped))
}

/// The listener's body: the subscribe, the first answer, the loop.
async fn listen_work(
    sender: &Sender<Sinks>,
    stopped: &(dyn Fn() -> bool + Sync),
) -> Result<(), Error> {
    // The bar's children inherit its file locks, and a subscribe left
    // behind holds the start lock open: the kernel is asked to take the
    // child down when the bar dies, whatever the death of it.
    let mut command = Command::new("pactl");
    command
        .arg("subscribe")
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // SAFETY: `pre_exec` only registers what the child runs after the
    // fork; the function it registers touches nothing of the parent's.
    let mut told = unsafe { command.pre_exec(die_with_the_bar) }.spawn()?;
    // The sinks' shape now, before any event tells of a change.
    answer(sender)?;
    let stdout = told.stdout.take().expect("the subscribe is piped");
    let fd = stdout.as_raw_fd();
    let mut lines = BufReader::new(stdout);
    let mut line = String::new();
    loop {
        if stopped() {
            let _ = told.kill();
            return Ok(());
        }
        line.clear();
        if lines.read_line(&mut line)? == 0 {
            let _ = told.kill();
            return Err(Error::BusEnded);
        }
        if !tells(&line) {
            continue;
        }
        // A change, or a storm of them, asks one answer: the storm has
        // QUIET to finish, and HELD at the most before it is answered
        // anyway.
        let held = Instant::now();
        while settles(&mut lines, fd, QUIET)? && held.elapsed() < HELD {}
        answer(sender)?;
    }
}

/// What the subscribe runs between its fork and its exec: the kernel is
/// asked to take it down when the bar dies, whatever the death of it —
/// the bar's children inherit its file locks, and a subscribe left
/// behind holds the start lock open.
fn die_with_the_bar() -> std::io::Result<()> {
    // SAFETY: the calls only read and set the child's own state.
    unsafe {
        if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        if libc::getppid() == 1 {
            return Err(std::io::Error::other(
                "the bar was gone before the subscribe began",
            ));
        }
        Ok(())
    }
}

/// Whether a line of the subscribe is about what the card shows. The
/// listener's own questions come back as clients coming and going — six
/// lines for one answer — and answering those is the loop that had a
/// machine hot from its boot.
fn tells(line: &str) -> bool {
    line.split(" on ").nth(1).is_some_and(|rest| {
        ["server #", "card #", "sink #"]
            .iter()
            .any(|kind| rest.starts_with(kind))
    })
}

/// Waits `quiet`, then takes what the subscribe said meanwhile: true
/// when something came, false when it stayed quiet.
fn settles(lines: &mut BufReader<impl Read>, fd: RawFd, quiet: Duration) -> Result<bool, Error> {
    std::thread::sleep(quiet);
    let mut came = false;
    let mut line = String::new();
    while queued(lines, fd) {
        line.clear();
        if lines.read_line(&mut line)? == 0 {
            return Err(Error::BusEnded);
        }
        came = true;
    }
    Ok(came)
}

/// Whether the subscribe has more to say without waiting for it: what
/// the reader holds, or what the pipe holds.
fn queued(lines: &BufReader<impl Read>, fd: RawFd) -> bool {
    if !lines.buffer().is_empty() {
        return true;
    }
    let mut asked = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: `poll` reads the one descriptor it is given and writes its
    // answer into the one field.
    unsafe { libc::poll(&mut asked, 1, 0) > 0 }
}

/// The sinks as `pactl` says them now, for the engine thread.
fn answer(sender: &Sender<Sinks>) -> Result<(), Error> {
    let list = Command::new("pactl")
        .arg("--format")
        .arg("json")
        .arg("list")
        .arg("sinks")
        .output()?;
    let default = Command::new("pactl").arg("get-default-sink").output()?;
    let list = String::from_utf8_lossy(&list.stdout);
    let default = String::from_utf8_lossy(&default.stdout).trim().to_owned();
    match sinks(&list, &default) {
        Some(sinks) => {
            sender.send(sinks);
            Ok(())
        }
        None => Err(Error::from(std::io::Error::other(
            "the sinks' JSON does not read",
        ))),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufReader, Write};
    use std::os::fd::AsRawFd;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    use nsh_dbus::Error;

    use super::{queued, settles, tells};

    #[test]
    fn the_listener_s_own_questions_do_not_ask_again() {
        // What one answer costs, as the subscribe says it: six clients,
        // and a client's stream is no sink either.
        for line in [
            "Event 'new' on client #585377",
            "Event 'change' on client #585377",
            "Event 'remove' on client #585377",
            "Event 'new' on client #585378",
            "Event 'change' on client #585378",
            "Event 'remove' on client #585378",
            "Event 'change' on sink-input #12",
        ] {
            assert!(!tells(line), "{line}");
        }
    }

    #[test]
    fn the_sinks_the_server_and_the_cards_ask() {
        for line in [
            "Event 'new' on sink #50",
            "Event 'change' on sink #49",
            "Event 'remove' on sink #50",
            "Event 'change' on server #0",
            "Event 'change' on card #0",
        ] {
            assert!(tells(line), "{line}");
        }
    }

    #[test]
    fn a_storm_is_taken_whole_and_the_quiet_is_known() {
        let (mut said, heard) = UnixStream::pair().expect("a pipe");
        let fd = heard.as_raw_fd();
        let mut lines = BufReader::new(heard);
        let quiet = Duration::from_millis(1);
        assert!(!queued(&lines, fd));
        assert!(!settles(&mut lines, fd, quiet).unwrap());
        // A storm: three lines at once are taken whole, and said.
        for line in [
            "Event 'change' on sink #49\n",
            "Event 'change' on sink #49\n",
            "Event 'new' on client #585377\n",
        ] {
            said.write_all(line.as_bytes()).expect("the pipe takes it");
        }
        assert!(queued(&lines, fd));
        assert!(settles(&mut lines, fd, quiet).unwrap());
        assert!(!queued(&lines, fd));
        // An end is an end.
        drop(said);
        assert!(matches!(
            settles(&mut lines, fd, quiet),
            Err(Error::BusEnded)
        ));
    }
}
