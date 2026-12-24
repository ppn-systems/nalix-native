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
        let removed = std::mem::take(&mut self.listeners.lock().unwrap_or_else(|e| e.into_inner()).entries);
        drop(removed); // not under the lock: a listener may own subscriptions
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
                for (id, listener) in snapshot {
                    // An earlier listener may have removed this one.
                    if !listeners.lock().unwrap_or_else(|e| e.into_inner()).entries.iter().any(|(i, _)| *i == id) {
                        continue;
                    }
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
    pub fn detach(mut self) {
        self.listeners = Weak::new();
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(listeners) = self.listeners.upgrade() {
            let mut guard = listeners.lock().unwrap_or_else(|e| e.into_inner());
            let index = guard.entries.iter().position(|(id, _)| *id == self.id);
            let removed = index.map(|i| guard.entries.remove(i));
            drop(guard);
            drop(removed); // not under the lock: the listener may own subscriptions
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_detached_subscription_holds_nothing() {
        let events = EventDispatcher::start().unwrap();
        events.subscribe(|_| {}).detach();
        assert_eq!(events.listeners.lock().unwrap().entries.len(), 1);
        assert_eq!(Arc::weak_count(&events.listeners), 0);
    }

    #[test]
    fn a_listener_may_own_a_subscription() {
        let (done, finished) = channel();
        std::thread::spawn(move || {
            let events = EventDispatcher::start().unwrap();
            let owner = |inner: Subscription| events.subscribe(move |_| _ = &inner);
            drop(owner(events.subscribe(|_| {})));
            owner(events.subscribe(|_| {})).detach();
            events.silence(Duration::MAX);
            assert_eq!(events.listeners.lock().unwrap().entries.len(), 0);
            done.send(()).unwrap();
        });
        finished.recv_timeout(Duration::from_secs(5)).unwrap();
    }
}
