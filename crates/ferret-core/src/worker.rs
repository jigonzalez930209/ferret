//! A tiny job helper: run a closure on a thread, deliver its result through a channel,
//! call a waker (the UI's `request_repaint`) when done, and support cancellation.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crossbeam_channel::{Receiver, Sender, unbounded};

/// Wakes the UI thread. The app passes `ctx.request_repaint()`.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

pub fn noop_waker() -> Waker {
    Arc::new(|| {})
}

/// Shared cancel flag.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    /// Whether it is the flag of the same job.
    pub fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// A running job producing messages of type `T`. Dropping it cancels it.
pub struct Job<T> {
    pub rx: Receiver<T>,
    pub cancel: Cancel,
}

impl<T> Job<T> {
    /// Messages received so far, without blocking.
    pub fn drain(&self) -> Vec<T> {
        self.rx.try_iter().collect()
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// Spawns `work(sender, cancel)`; every send wakes the UI.
pub fn spawn<T, F>(name: &str, waker: Waker, work: F) -> Job<T>
where
    T: Send + 'static,
    F: FnOnce(&Emitter<T>, &Cancel) + Send + 'static,
{
    let (tx, rx) = unbounded();
    let cancel = Cancel::new();
    let emitter = Emitter { tx, waker };
    let flag = cancel.clone();
    let spawned = std::thread::Builder::new()
        .name(format!("ferret-{name}"))
        .spawn(move || work(&emitter, &flag));
    if let Err(error) = spawned {
        log::error!("cannot spawn worker {name}: {error}");
    }
    Job { rx, cancel }
}

/// Sends messages and wakes the UI.
pub struct Emitter<T> {
    tx: Sender<T>,
    waker: Waker,
}

impl<T> Emitter<T> {
    /// Returns false when the receiver is gone (job dropped).
    pub fn send(&self, value: T) -> bool {
        let ok = self.tx.send(value).is_ok();
        (self.waker)();
        ok
    }
}
