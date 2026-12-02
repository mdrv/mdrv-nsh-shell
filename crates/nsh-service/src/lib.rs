//! What a service module's thread and the nsh engine thread share.
//!
//! A service (a compositor's sockets, D-Bus, a daemon's events) is read
//! from a thread of its own, since the engine thread must never wait on
//! a system; and the engine's reactive graph is thread-local, so nothing
//! there can be set from the thread either. The two meet in a
//! [`channel`]: the thread [`Sender::send`]s updates from anywhere, the
//! engine's task [`Receiver::next`]s them and wakes only then. A
//! [`Stop`] flag lets the engine end the thread without joining it. A
//! service's engine-side task is a [`Deliver`]: it applies each update
//! as it comes, and stops the thread when it is dropped.

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

/// How long a waiting thread sleeps between looks at its [`Stop`] flag.
const STOP_SLICE: Duration = Duration::from_millis(50);

struct Queue<T> {
    items: VecDeque<T>,
    waker: Option<Waker>,
    closed: bool,
}

fn lock<T>(queue: &Mutex<Queue<T>>) -> MutexGuard<'_, Queue<T>> {
    queue
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A thread's end of a [`channel`]: send from any thread.
pub struct Sender<T> {
    queue: Arc<Mutex<Queue<T>>>,
}

impl<T> std::fmt::Debug for Sender<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sender")
    }
}

impl<T> Clone for Sender<T> {
    fn clone(&self) -> Self {
        Self {
            queue: Arc::clone(&self.queue),
        }
    }
}

impl<T> Sender<T> {
    /// Queues `item` and wakes the engine when it waits for one.
    pub fn send(&self, item: T) {
        let waker = {
            let mut queue = lock(&self.queue);
            queue.items.push_back(item);
            queue.waker.take()
        };
        // Outside the lock: the waker may poll the receiver at once.
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// The thread is done: nothing more comes, and the receiver's [`None`]
    /// follows the items still queued.
    pub fn close(&self) {
        let waker = {
            let mut queue = lock(&self.queue);
            queue.closed = true;
            queue.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// The engine thread's end of a [`channel`].
pub struct Receiver<T> {
    queue: Arc<Mutex<Queue<T>>>,
}

impl<T> std::fmt::Debug for Receiver<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Receiver")
    }
}

impl<T> Receiver<T> {
    /// The next item, or `Pending` until one is sent; `None` once every
    /// sender closed the channel and the queue is empty.
    pub fn poll_next(&mut self, cx: &mut Context<'_>) -> Poll<Option<T>> {
        let mut queue = lock(&self.queue);
        if let Some(item) = queue.items.pop_front() {
            return Poll::Ready(Some(item));
        }
        if queue.closed {
            return Poll::Ready(None);
        }
        queue.waker = Some(cx.waker().clone());
        Poll::Pending
    }

    /// Waits for the next item; `None` once the channel is closed.
    #[allow(
        clippy::should_implement_trait,
        reason = "it is the channel's next item, as a stream's, not an iterator's"
    )]
    pub fn next(&mut self) -> Next<'_, T> {
        Next { receiver: self }
    }
}

/// The future behind [`Receiver::next`].
pub struct Next<'a, T> {
    receiver: &'a mut Receiver<T>,
}

impl<T> Future for Next<'_, T> {
    type Output = Option<T>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.get_mut().receiver.poll_next(cx)
    }
}

/// A queue between a service's thread and the engine thread.
pub fn channel<T>() -> (Sender<T>, Receiver<T>) {
    let queue = Arc::new(Mutex::new(Queue {
        items: VecDeque::new(),
        waker: None,
        closed: false,
    }));
    (
        Sender {
            queue: Arc::clone(&queue),
        },
        Receiver { queue },
    )
}

/// Set by the engine to end a service's thread; the thread looks at it
/// between its waits, so a wait is cut into short sleeps.
#[derive(Clone, Debug, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    /// Not stopped.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether [`Stop::stop`] was called.
    pub fn stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// Ends the thread at its next look.
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Sleeps for `duration` in slices, ending early once stopped:
    /// whether it was stopped.
    pub fn sleep(&self, duration: Duration) -> bool {
        let mut waited = Duration::ZERO;
        while waited < duration {
            if self.stopped() {
                return true;
            }
            let slice = STOP_SLICE.min(duration - waited);
            std::thread::sleep(slice);
            waited += slice;
        }
        self.stopped()
    }

    /// Spawns the service's thread, named as given, and hands the flag
    /// that ends it. The thread's result is its own to log.
    pub fn spawn(name: &str, run: impl FnOnce(Stop) + Send + 'static) -> std::io::Result<Self> {
        let stop = Stop::new();
        let thread_stop = stop.clone();
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || run(thread_stop))?;
        Ok(stop)
    }
}

/// How long to wait before trying a service again: it doubles from the
/// first wait up to a longest one, and starts over after a connection
/// held.
#[derive(Clone, Copy, Debug)]
pub struct Backoff {
    first: Duration,
    longest: Duration,
    current: Duration,
}

impl Backoff {
    /// Waits starting at `first`, never longer than `longest`.
    pub fn new(first: Duration, longest: Duration) -> Self {
        Self {
            first,
            longest,
            current: first,
        }
    }

    /// How long to wait now; the next one is twice as long, up to the
    /// longest.
    pub fn wait(&mut self) -> Duration {
        let current = self.current;
        self.current = (self.current * 2).min(self.longest);
        current
    }

    /// A connection held: wait the first amount again next time.
    pub fn reset(&mut self) {
        self.current = self.first;
    }
}

/// The engine thread's side: takes what the listener learned, as
/// `apply` says, until the listener ends. Dropping it stops the
/// listener.
pub struct Deliver<Update> {
    /// What the listener sends.
    pub receiver: Receiver<Update>,
    /// What to do with it, on the engine thread.
    pub apply: Rc<dyn Fn(Update)>,
    /// The listener's, to stop it.
    pub stop: Stop,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_come_in_order_and_the_close_follows_them() {
        let (sender, receiver) = channel();
        sender.send(1);
        sender.send(2);
        sender.close();
        let mut receiver = receiver;
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);
        assert_eq!(receiver.poll_next(&mut cx), Poll::Ready(Some(1)));
        assert_eq!(receiver.poll_next(&mut cx), Poll::Ready(Some(2)));
        assert_eq!(receiver.poll_next(&mut cx), Poll::Ready(None));
    }

    #[test]
    fn a_pending_receiver_is_woken_by_a_send() {
        let (sender, receiver) = channel::<u8>();
        let mut receiver = receiver;
        let (waker, woke) = recording_waker();
        let mut cx = Context::from_waker(&waker);
        assert_eq!(receiver.poll_next(&mut cx), Poll::Pending);
        sender.send(7);
        assert!(woke.load(Ordering::Relaxed));
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);
        assert_eq!(receiver.poll_next(&mut cx), Poll::Ready(Some(7)));
    }

    #[test]
    fn a_stop_ends_a_sleep_early_and_a_backoff_doubles_to_its_longest() {
        let stop = Stop::new();
        assert!(!stop.sleep(Duration::from_millis(10)));
        let early = stop.clone();
        std::thread::spawn(move || early.stop());
        assert!(stop.sleep(Duration::from_secs(5)));

        let mut backoff = Backoff::new(Duration::from_millis(100), Duration::from_millis(300));
        assert_eq!(backoff.wait(), Duration::from_millis(100));
        assert_eq!(backoff.wait(), Duration::from_millis(200));
        assert_eq!(backoff.wait(), Duration::from_millis(300));
        assert_eq!(backoff.wait(), Duration::from_millis(300));
        backoff.reset();
        assert_eq!(backoff.wait(), Duration::from_millis(100));
    }

    #[test]
    fn a_spawned_thread_ends_at_its_stop() {
        let (done, done_rx) = std::sync::mpsc::channel();
        let stop = Stop::spawn("nsh-service-test", move |stop| {
            stop.sleep(Duration::from_secs(30));
            let _ = done.send(());
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(80));
        stop.stop();
        done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the thread left its sleep");
    }

    /// A waker that records it was woken.
    fn recording_waker() -> (Waker, Arc<AtomicBool>) {
        use std::task::Wake;

        struct Flag(Arc<AtomicBool>);
        impl Wake for Flag {
            fn wake(self: Arc<Self>) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        let woke = Arc::new(AtomicBool::new(false));
        (Waker::from(Arc::new(Flag(Arc::clone(&woke)))), woke)
    }
}
