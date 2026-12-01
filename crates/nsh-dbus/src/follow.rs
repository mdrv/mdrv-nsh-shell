//! The shape every service module's listener has: a thread of its own
//! that connects, follows the bus until it goes, waits and tries again;
//! and the engine thread's task that takes what it learned.

use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};
use std::time::Duration;

use nsh_service::{Backoff, Sender};

use super::Error;

/// One connection's work, on the listener's thread.
pub type Listen<'a> = Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>>;

/// The listener's thread: `listen` once, then again after `gone` tells
/// the engine thread the bus went, waiting a little longer each time
/// (200 ms, then twice, up to 2 s; a connection held for a second
/// starts it over). Dropping what [`follow`] returns ends the thread.
pub fn follow<Update: Send + Clone + 'static>(
    thread: &str,
    address: Option<String>,
    listen: impl for<'a> Fn(
        Option<&'a str>,
        &'a Sender<Update>,
        &'a (dyn Fn() -> bool + Sync),
    ) -> Listen<'a>
    + Send
    + Sync
    + 'static,
    gone: Update,
    sender: Sender<Update>,
) -> std::io::Result<nsh_service::Stop> {
    nsh_service::Stop::spawn(thread, move |stop| {
        let mut backoff = Backoff::new(BACKOFF_START, BACKOFF_MAX);
        while !stop.stopped() {
            let held = std::time::Instant::now();
            let outcome =
                async_io::block_on(listen(address.as_deref(), &sender, &|| stop.stopped()));
            match outcome {
                Ok(()) => break,
                Err(Error::BusEnded) => log::warn!("the bus went away"),
                Err(error) => log::warn!("the bus was lost: {error}"),
            }
            if held.elapsed() >= Duration::from_secs(1) {
                backoff.reset();
            }
            sender.send(gone.clone());
            if stop.sleep(backoff.wait()) {
                break;
            }
        }
        sender.close();
    })
}

/// How long to wait before asking the bus again, first and at most.
const BACKOFF_START: Duration = Duration::from_millis(200);
const BACKOFF_MAX: Duration = Duration::from_secs(2);

/// The engine thread's side: takes what the listener learned, as
/// `apply` says, until the listener ends. Dropping it stops the
/// listener.
pub struct Deliver<Update> {
    /// What the listener sends.
    pub receiver: nsh_service::Receiver<Update>,
    /// What to do with it, on the engine thread.
    pub apply: Rc<dyn Fn(Update)>,
    /// The listener's, to stop it.
    pub stop: nsh_service::Stop,
}

impl<Update> Future for Deliver<Update> {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        loop {
            match this.receiver.poll_next(cx) {
                Poll::Ready(Some(update)) => (this.apply)(update),
                Poll::Ready(None) => return Poll::Ready(()),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

impl<Update> Drop for Deliver<Update> {
    fn drop(&mut self) {
        self.stop.stop();
    }
}
