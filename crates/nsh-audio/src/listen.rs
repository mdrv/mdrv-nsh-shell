//! The listener's thread: what the sinks say reaches the engine as
//! answers.

use std::future::Future;
use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::pin::Pin;
use std::process::{Command, Stdio};

use nsh_dbus::Error;
use nsh_service::Sender;

use crate::decode::sinks;
use crate::model::Sinks;

/// One connection's work, on the listener's thread.
pub type Listen<'a> = Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>>;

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
    // SAFETY: `pre_exec` only registers what the child runs after the
    // fork; nothing here touches a pointer or a thread.
    let mut told = unsafe {
        Command::new("pactl")
            .arg("subscribe")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .pre_exec(|| unsafe {
                // SAFETY: the calls only read and set the child's own state.
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::getppid() == 1 {
                    return Err(std::io::Error::other(
                        "the bar was gone before the subscribe began",
                    ));
                }
                Ok(())
            })
            .spawn()?
    };
    // The sinks' shape now, before any event tells of a change.
    answer(sender)?;
    let mut lines = BufReader::new(told.stdout.take().expect("the subscribe is piped")).lines();
    loop {
        if stopped() {
            let _ = told.kill();
            return Ok(());
        }
        match lines.next() {
            Some(Ok(_event)) => answer(sender)?,
            Some(Err(error)) => {
                let _ = told.kill();
                return Err(Error::from(error));
            }
            None => {
                let _ = told.kill();
                return Err(Error::BusEnded);
            }
        }
    }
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
