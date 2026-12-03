//! The shape every service module's listener has: a thread of its own
//! that connects, follows the bus until it goes, waits and tries again;
//! and the engine thread's task that takes what it learned.

use std::future::Future;
use std::pin::Pin;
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

#[cfg(test)]
mod tests {
    use super::follow;
    use crate::Error;
    use nsh_service::{Sender, channel};
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use std::sync::mpsc;
    use std::time::Duration;

    /// A listen that fails from the plan's queue, then ends the bus
    /// with a success.
    fn planned(
        plan: Mutex<VecDeque<Option<Error>>>,
        listens: mpsc::Sender<()>,
    ) -> impl for<'a> Fn(
        Option<&'a str>,
        &'a Sender<u32>,
        &'a (dyn Fn() -> bool + Sync),
    ) -> super::Listen<'a>
    + Send
    + Sync
    + 'static {
        move |_: Option<&str>, _: &Sender<u32>, _: &(dyn Fn() -> bool + Sync)| {
            let outcome = plan.lock().unwrap().pop_front().flatten();
            let _ = listens.send(());
            let work: super::Listen<'_> = Box::pin(async move {
                match outcome {
                    Some(error) => Err(error),
                    None => Ok(()),
                }
            });
            work
        }
    }

    #[test]
    fn the_thread_takes_the_bus_ending_and_the_bus_coming_back() {
        let (sender, mut receiver) = channel();
        let (listens, heard) = mpsc::channel();
        let stop = follow(
            "test",
            None,
            planned(
                Mutex::new(VecDeque::from(vec![
                    Some(Error::BusEnded),
                    Some(Error::Thread(std::io::Error::other("the session went"))),
                ])),
                listens,
            ),
            7,
            sender,
        )
        .unwrap();
        // Two ends: `gone` twice, then the bus is done and the channel
        // closes.
        assert_eq!(
            async_io::block_on(receiver.next()),
            Some(7),
            "the first end tells the engine thread"
        );
        assert_eq!(
            async_io::block_on(receiver.next()),
            Some(7),
            "the second end tells it again"
        );
        assert_eq!(
            async_io::block_on(receiver.next()),
            None,
            "a done bus ends the listener, not another gone"
        );
        drop(stop);
        assert!(heard.recv_timeout(Duration::from_secs(1)).is_ok());
    }

    #[test]
    fn the_stop_ends_a_listener_the_bus_would_keep() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let (sender, mut receiver) = channel();
        let listens = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&listens);
        let stop = follow(
            "test",
            None,
            move |_: Option<&str>, _: &Sender<u32>, _: &(dyn Fn() -> bool + Sync)| {
                counter.fetch_add(1, Ordering::Relaxed);
                let work: super::Listen<'_> = Box::pin(async { Err(Error::BusEnded) });
                work
            },
            0,
            sender,
        )
        .unwrap();
        // The bus never comes back; the stop ends the thread at its
        // next wait all the same.
        stop.stop();
        let at = listens.load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(
            listens.load(Ordering::Relaxed),
            at,
            "a stopped listener stops listening"
        );
        // And the engine thread's side closes rather than waits.
        let end = std::sync::mpsc::sync_channel::<Option<u32>>(1);
        std::thread::spawn(move || {
            let said = async_io::block_on(receiver.next());
            let _ = end.0.send(said);
        });
        // The end arrives within a wait or two, not never.
        let said = end
            .1
            .recv_timeout(Duration::from_secs(3))
            .expect("the listener's side closes after the stop");
        assert_eq!(said, None);
    }
}
