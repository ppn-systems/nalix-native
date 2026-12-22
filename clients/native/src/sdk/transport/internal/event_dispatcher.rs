use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, Weak};
use std::thread::ThreadId;
use std::time::Duration;

use super::spawn;
use crate::abstractions::networking::packets::Packet;
use crate::abstractions::status::{NalixError, Result};
use crate::sdk::transport::ConnectivityState;

pub enum Event {
    Packet(Packet),
    State(ConnectivityState),
    /// The connection ended, on request or not.
    Disconnected(NalixError),
    /// An inbound frame was dropped.
    Error(NalixError),
    /// The session became authenticated.
    Ready,
}

enum Message {
    Event(Event),
    Barrier(Sender<()>),
}

type Listener = Arc<dyn Fn(&Event) + Send + Sync>;

#[derive(Default)]
struct Listeners {
    next_id: u64,
    entries: Vec<(u64, Listener)>,
}

type SharedListeners = Arc<Mutex<Listeners>>;

/// Delivers events to listeners on a thread of its own, in order. A listener may therefore block or make requests
/// without holding up the connection; events queue up meanwhile.
/// Counterpart of Nalix.SDK.Transport.Internal.SessionEventDispatcher.
pub struct EventDispatcher {
    queue: Sender<Message>,
    listeners: SharedListeners,
    thread: ThreadId,
}

impl EventDispatcher {
    pub fn start() -> Result<Self> {
        let (queue, messages) = channel();
        let listeners = SharedListeners::default();
        let shared = listeners.clone();
        let thread = spawn("nalix-events", move || dispatch(messages, shared))?;
        Ok(Self { queue, listeners, thread })
    }

    pub fn emit(&self, event: Event) {
        let _ = self.queue.send(Message::Event(event));
    }

    pub fn subscribe(&self, listener: impl Fn(&Event) + Send + Sync + 'static) -> Subscription {
        let mut listeners = self.listeners.lock().unwrap_or_else(|e| e.into_inner());
        listeners.next_id += 1;
        let id = listeners.next_id;
        listeners.entries.push((id, Arc::new(listener)));
        Subscription { id, listeners: Arc::downgrade(&self.listeners) }
    }

    /// Removes every listener and waits until none is running any more. Called from a listener, it does not wait.
    pub fn silence(&self, timeout: Duration) {
        self.listeners.lock().unwrap_or_else(|e| e.into_inner()).entries.clear();
        if std::thread::current().id() != self.thread {
            let (done, wait) = channel();
            if self.queue.send(Message::Barrier(done)).is_ok() {
                let _ = wait.recv_timeout(timeout);
            }
        }
    }
}

fn dispatch(messages: Receiver<Message>, listeners: SharedListeners) {
    for message in messages {
        match message {
            Message::Event(event) => {
                let snapshot = listeners.lock().unwrap_or_else(|e| e.into_inner()).entries.clone();
                for (_, listener) in snapshot {
                    // A listener's panic is its own; it must not end event delivery.
                    let _ = catch_unwind(AssertUnwindSafe(|| listener(&event)));
                }
            }
            Message::Barrier(done) => drop(done),
        }
    }
}

/// Keeps a listener registered; dropping it unsubscribes.
#[must_use = "dropping the subscription unsubscribes at once"]
pub struct Subscription {
    id: u64,
    listeners: Weak<Mutex<Listeners>>,
}

impl Subscription {
    /// Keeps the listener registered for the life of the session.
    pub fn detach(self) {
        std::mem::forget(self);
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(listeners) = self.listeners.upgrade() {
            listeners.lock().unwrap_or_else(|e| e.into_inner()).entries.retain(|(id, _)| *id != self.id);
        }
    }
}
