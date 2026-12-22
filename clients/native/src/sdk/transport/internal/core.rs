use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use super::connection::{Connection, ConnectionHandler};
use super::event_dispatcher::{Event, EventDispatcher};
use super::packet_routes::PacketRoutes;
use super::pending_requests::{PendingRequests, Predicate};
use super::{frame_transport, keep_alive, reconnect};
use crate::abstractions::networking::packets::{Packet, PacketHeader};
use crate::abstractions::networking::protocols::ProtocolReason;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::codec::protocol_frames::Directive;
use crate::codec::transforms::frame_pipeline::{self, Encryption};
use crate::sdk::options::SessionOptions;
use crate::sdk::transport::{ConnectivityState, SessionState};

/// Bound of the closing handshake, the one Nalix hosts use.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

struct Link {
    id: u64,
    connection: Connection,
    authenticated: bool,
}

struct Recovery {
    thread: Option<ThreadId>,
}

struct Shared {
    state: SessionState,
    connectivity: ConnectivityState,
    link: Option<Link>,
    next_link: u64,
    /// Counts disconnect() calls: whatever began under an older epoch must not publish its result.
    epoch: u64,
    /// Set while auto-reconnect is at work.
    recovery: Option<Recovery>,
    /// Why the last recovery ended without success.
    recovery_error: Option<NalixError>,
    negotiations: u32,
}

impl Shared {
    /// Whether a recovery is running and the caller is not part of it.
    fn is_recovering_elsewhere(&self) -> bool {
        self.recovery.as_ref().is_some_and(|r| r.thread != Some(std::thread::current().id()))
    }
}

/// Lets background threads wait for changes without keeping the session alive.
pub struct Signal {
    shared: Mutex<Shared>,
    changed: Condvar,
}

impl Signal {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Waits until `keep_waiting` is false or `timeout` passed. Returns whether it still held at the end.
    fn wait_while(&self, timeout: Option<Duration>, keep_waiting: impl Fn(&Shared) -> bool) -> bool {
        let deadline = timeout.and_then(|t| Instant::now().checked_add(t));
        let mut shared = self.lock();
        while keep_waiting(&shared) {
            shared = match deadline {
                None => self.changed.wait(shared).unwrap_or_else(|e| e.into_inner()),
                Some(deadline) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return true;
                    }
                    self.changed.wait_timeout(shared, left).unwrap_or_else(|e| e.into_inner()).0
                }
            };
        }
        false
    }

    /// Sleeps for `duration`; returns false early when connection `link` is gone.
    pub fn sleep_while_linked(&self, link: u64, duration: Duration) -> bool {
        self.wait_while(Some(duration), |s| s.link.as_ref().is_some_and(|l| l.id == link))
    }

    /// Sleeps for `duration`; returns false early when the session was disconnected.
    pub fn sleep_while_epoch(&self, epoch: u64, duration: Duration) -> bool {
        self.wait_while(Some(duration), |s| s.epoch == epoch)
    }
}

/// The state machine behind a session: which connection is current, under which key frames travel, and who is told.
///
/// Everything mutable sits behind one lock. Encoding and queueing a frame happen under it, so envelope sequence numbers
/// leave in order and a key switch falls exactly between two frames. No callback runs while it is held. The pending
/// requests and the routes have their own locks, which are only ever taken after this one.
pub struct Core {
    pub options: SessionOptions,
    pub events: EventDispatcher,
    pub routes: Arc<PacketRoutes>,
    pending: PendingRequests,
    signal: Arc<Signal>,
    connecting: Mutex<()>,
    next_sequence: AtomicU16,
    this: Weak<Core>,
}

impl Core {
    pub fn new(options: SessionOptions, state: SessionState) -> Result<Arc<Self>> {
        let events = EventDispatcher::start()?;
        let shared = Shared {
            state,
            connectivity: ConnectivityState::Idle,
            link: None,
            next_link: 1,
            epoch: 0,
            recovery: None,
            recovery_error: None,
            negotiations: 0,
        };
        Ok(Arc::new_cyclic(|this| Self {
            options,
            events,
            routes: Arc::default(),
            pending: PendingRequests::default(),
            signal: Arc::new(Signal { shared: Mutex::new(shared), changed: Condvar::new() }),
            connecting: Mutex::new(()),
            next_sequence: AtomicU16::new(0),
            this: this.clone(),
        }))
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.signal.lock()
    }

    pub fn signal(&self) -> Arc<Signal> {
        self.signal.clone()
    }

    pub fn with_state<R>(&self, access: impl FnOnce(&mut SessionState) -> R) -> R {
        access(&mut self.lock().state)
    }

    pub fn connectivity(&self) -> ConnectivityState {
        self.lock().connectivity
    }

    pub fn epoch(&self) -> u64 {
        self.lock().epoch
    }

    pub fn is_connected(&self) -> bool {
        self.lock().link.is_some()
    }

    pub fn is_negotiating(&self) -> bool {
        self.lock().negotiations > 0
    }

    fn set_connectivity(&self, shared: &mut Shared, connectivity: ConnectivityState) {
        if shared.connectivity != connectivity {
            shared.connectivity = connectivity;
            self.events.emit(Event::State(connectivity));
        }
        self.signal.changed.notify_all();
    }

    // ---- Connection --------------------------------------------------------------------------------------------------

    /// Opens the transport unless it is open. `epoch` is set by auto-reconnect: the attempt is void in another epoch.
    pub fn connect(&self, epoch: Option<u64>) -> Result<()> {
        if epoch.is_none() && self.lock().is_recovering_elsewhere() {
            return self.wait_until_ready(Some(self.options.connect_timeout));
        }
        let _one_at_a_time = self.connecting.lock().unwrap_or_else(|e| e.into_inner());
        let cancelled = || {
            NalixError::new(StatusCode::Cancelled, "Disconnected while connecting")
                .with_reason(ProtocolReason::CANCELLED)
        };

        let started = {
            let mut shared = self.lock();
            if epoch.is_some_and(|e| e != shared.epoch) {
                return Err(cancelled());
            }
            if shared.link.is_some() {
                return Ok(());
            }
            self.set_connectivity(&mut shared, ConnectivityState::Connecting);
            shared.epoch
        };
        let transport = frame_transport::open(&self.options);

        let mut shared = self.lock();
        if shared.epoch != started {
            return Err(cancelled());
        }
        let id = shared.next_link;
        shared.next_link += 1;
        let handler = Box::new(LinkHandler { core: self.this.clone(), link: id });
        // The I/O thread may deliver a frame at once; it waits for this lock and then finds its link in place.
        match transport.and_then(|t| Connection::start(t, handler)) {
            Ok(connection) => {
                shared.link = Some(Link { id, connection, authenticated: false });
                self.set_connectivity(&mut shared, ConnectivityState::Ready);
            }
            Err(error) => {
                self.set_connectivity(&mut shared, ConnectivityState::TransientFailure);
                return Err(error);
            }
        }
        drop(shared);
        self.this.upgrade().map_or(Ok(()), |core| keep_alive::start(&core, id))
    }

    /// Closes the connection, stops auto-reconnect and fails pending requests with CANCELLED.
    pub fn disconnect(&self) {
        let link = {
            let mut shared = self.lock();
            shared.epoch += 1;
            shared.recovery = None;
            let link = shared.link.take();
            self.set_connectivity(&mut shared, ConnectivityState::Shutdown);
            // Under the lock: afterwards another thread may connect again and register requests that must live.
            let error = disconnected();
            self.fail_waiting(&error);
            if link.is_some() {
                self.events.emit(Event::Disconnected(error));
            }
            link
        };
        if let Some(link) = link {
            link.connection.close(CLOSE_TIMEOUT);
        }
    }

    /// Replaces the connection after the server rejected a resume, without the effects of an intentional disconnect.
    pub fn reopen(&self, epoch: u64) -> Result<()> {
        let link = {
            let mut shared = self.lock();
            if shared.epoch == epoch {
                shared.link.take()
            } else {
                None
            }
        };
        drop(link);
        self.connect(Some(epoch))
    }

    /// Connection `link` ended without being asked to.
    pub fn on_lost(&self, link: u64, error: NalixError) {
        let (lost, recover) = {
            let mut shared = self.lock();
            if shared.link.as_ref().is_none_or(|l| l.id != link) {
                return;
            }
            let lost = shared.link.take();
            self.set_connectivity(&mut shared, ConnectivityState::TransientFailure);
            self.fail_waiting(&error); // under the lock, as in disconnect()
            self.events.emit(Event::Disconnected(error));
            // A drop during a recovery makes the running attempt fail; it must not start a second recovery.
            let recover = self.options.auto_reconnect && shared.recovery.is_none();
            if recover {
                shared.recovery = Some(Recovery { thread: None });
                shared.recovery_error = None;
            }
            (lost, recover.then_some(shared.epoch))
        };
        drop(lost);
        if let (Some(epoch), Some(core)) = (recover, self.this.upgrade()) {
            reconnect::start(&core, epoch);
        }
    }

    fn fail_waiting(&self, error: &NalixError) {
        self.pending.fail_all(error);
        self.routes.fail_all(error);
    }

    /// Drops the connection of a failed reconnect attempt.
    pub fn drop_link(&self, error: &NalixError) {
        let id = self.lock().link.as_ref().map(|l| l.id);
        if let Some(id) = id {
            self.on_lost(id, error.clone());
        }
    }

    pub fn enter_recovery_thread(&self, epoch: u64) {
        let mut shared = self.lock();
        if shared.epoch == epoch {
            shared.recovery = Some(Recovery { thread: Some(std::thread::current().id()) });
        }
    }

    /// Declares the session recovered. Returns false when its connection is gone again.
    pub fn finish_recovery(&self, epoch: u64) -> bool {
        let mut shared = self.lock();
        let Some(link) = shared.link.as_ref().filter(|_| shared.epoch == epoch) else {
            return false;
        };
        if link.authenticated {
            self.events.emit(Event::Ready);
        }
        shared.recovery = None;
        self.signal.changed.notify_all();
        true
    }

    pub fn give_up_recovery(&self, epoch: u64, error: NalixError) {
        let mut shared = self.lock();
        if shared.epoch == epoch {
            shared.recovery = None;
            shared.recovery_error = Some(error);
            self.signal.changed.notify_all();
        }
    }

    /// Waits for a running auto-reconnect, then reports whether the session is connected.
    pub fn wait_until_ready(&self, timeout: Option<Duration>) -> Result<()> {
        let timed_out = self.signal.wait_while(timeout, Shared::is_recovering_elsewhere);
        let shared = self.lock();
        if timed_out {
            return Err(NalixError::new(StatusCode::Unavailable, "The session did not reconnect in time"));
        }
        match (&shared.link, &shared.recovery_error) {
            (Some(_), _) => Ok(()),
            (None, Some(error)) => Err(error.clone()),
            (None, None) => Err(not_connected()),
        }
    }

    // ---- Authentication ----------------------------------------------------------------------------------------------

    pub fn is_authenticated(&self) -> bool {
        self.lock().link.as_ref().is_some_and(|l| l.authenticated)
    }

    /// Runs a handshake or resume; keep-alive pings pause meanwhile.
    pub fn negotiate<T>(&self, exchange: impl FnOnce() -> Result<T>) -> Result<T> {
        self.lock().negotiations += 1;
        let result = exchange();
        self.lock().negotiations -= 1;
        result
    }

    /// The current connection is authenticated. During a recovery the event waits for the hooks.
    pub fn mark_authenticated(&self) {
        let mut shared = self.lock();
        if let Some(link) = &mut shared.link {
            link.authenticated = true;
        }
        if shared.recovery.is_none() {
            self.events.emit(Event::Ready);
        }
    }

    // ---- Frames ------------------------------------------------------------------------------------------------------

    /// The next sequence id, 1..=65535.
    pub fn next_sequence_id(&self) -> u16 {
        loop {
            let id = self.next_sequence.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
            if id != 0 {
                return id;
            }
        }
    }

    /// `packet` with a sequence id: its own, or a new one when it has none.
    pub fn stamp(&self, packet: &Packet) -> Packet {
        let sequence_id = match packet.header.sequence_id {
            0 => self.next_sequence_id(),
            id => id,
        };
        Packet { header: PacketHeader { sequence_id, ..packet.header }, payload: packet.payload.clone() }
    }

    /// Encodes and queues a frame, then applies `after` to the session state before any later frame is encoded.
    pub fn transmit(
        &self,
        packet: &Packet,
        encrypt: Option<bool>,
        after: impl FnOnce(&mut SessionState),
    ) -> Result<()> {
        let mut guard = self.lock();
        let shared = &mut *guard;
        if shared.is_recovering_elsewhere() {
            return Err(not_connected()); // not authenticated yet
        }
        let link = shared.link.as_ref().ok_or_else(not_connected)?;
        let state = &mut shared.state;

        let encryption = if encrypt.unwrap_or(state.encryption_enabled) {
            let key = state.secret.as_ref().ok_or_else(|| {
                NalixError::new(StatusCode::FailedPrecondition, "The session has no key to encrypt with")
            })?;
            Some(Encryption { key, suite: state.suite, sequence: state.send_sequence.issue()? })
        } else {
            None
        };
        let bytes = frame_pipeline::encode(packet, self.options.compression_threshold, encryption)?;
        if bytes.len() > self.options.max_message_size {
            let text = format!("Frame of {} bytes exceeds max_message_size", bytes.len());
            return Err(NalixError::new(StatusCode::ResourceExhausted, text));
        }
        link.connection.send(bytes)?;
        after(state);
        Ok(())
    }

    /// One attempt of a request.
    pub fn exchange(&self, packet: &Packet, options: Exchange) -> Result<Packet> {
        let reply = self.pending.register(packet.header.sequence_id, packet.header.opcode, options.predicate);
        self.transmit(packet, options.encrypt, options.after_send)?;
        reply.wait(options.timeout)
    }

    fn on_frame(&self, link: u64, bytes: &[u8]) {
        let decoded = {
            let mut guard = self.lock();
            if guard.link.as_ref().is_none_or(|l| l.id != link) {
                return;
            }
            decode(&mut guard.state, bytes)
        };
        match decoded {
            Ok(packet) => self.route(packet),
            Err(dropped) => {
                if let Some(sequence_id) = dropped.answers {
                    // The caller learns why its reply was unusable instead of running into the timeout.
                    let _ = self.pending.fail(sequence_id, |_| true, dropped.error.clone())
                        || self.routes.fail(sequence_id, |_| true, &dropped.error);
                }
                self.events.emit(Event::Error(dropped.error));
            }
        }
    }

    fn route(&self, packet: Packet) {
        if Directive::is_directive(&packet) {
            if let Ok(directive) = Directive::from_packet(&packet) {
                let refuses = |opcode| directive.rejects(opcode);
                let (sequence_id, error) = (packet.header.sequence_id, directive.to_error());
                if self.pending.fail(sequence_id, refuses, error.clone())
                    || self.routes.fail(sequence_id, refuses, &error)
                {
                    return;
                }
            }
        }
        if let Some(packet) = self.pending.resolve(packet).err().and_then(|p| self.routes.deliver(p)) {
            self.events.emit(Event::Packet(packet));
        }
    }
}

impl Drop for Core {
    /// Channels and streams may outlive the session; they must not wait for it for ever.
    fn drop(&mut self) {
        self.routes.fail_all(&disconnected());
    }
}

struct Dropped {
    error: NalixError,
    /// Sequence id of the request the frame may have answered.
    answers: Option<u16>,
}

/// Decrypts, decompresses and replay-checks one frame.
fn decode(state: &mut SessionState, bytes: &[u8]) -> std::result::Result<Packet, Dropped> {
    let mut decoded = frame_pipeline::decode(bytes, state.secret.as_deref());
    let mut counter = &mut state.receive_sequence;
    match (&decoded, &mut state.previous) {
        (Err(_), Some((key, received))) => {
            if let Ok(late) = frame_pipeline::decode(bytes, Some(key)) {
                decoded = Ok(late);
                counter = received;
            }
        }
        (Ok((_, Some(_))), previous) => *previous = None, // the server uses the new key now
        _ => {}
    }

    let (packet, sequence) =
        decoded.map_err(|error| Dropped { error, answers: PacketHeader::decode(bytes).ok().map(|h| h.sequence_id) })?;
    if let Some(sequence) = sequence {
        if !counter.is_valid(sequence) {
            let text = format!("Replayed or stale frame dropped (sequence {sequence})");
            let error = NalixError::new(StatusCode::AlreadyExists, text).with_reason(ProtocolReason::REPLAY_DETECTED);
            // A replayed frame must not be able to fail a live request.
            return Err(Dropped { error, answers: None });
        }
        counter.accept(sequence);
    }
    Ok(packet)
}

/// Parameters of [`Core::exchange`].
pub struct Exchange {
    pub timeout: Duration,
    pub encrypt: Option<bool>,
    pub predicate: Option<Predicate>,
    pub after_send: Box<dyn FnOnce(&mut SessionState)>,
}

impl Exchange {
    pub fn new(timeout: Duration) -> Self {
        Self { timeout, encrypt: None, predicate: None, after_send: Box::new(|_| {}) }
    }

    /// A plaintext protocol exchange answered by the first packet `predicate` accepts.
    pub fn plaintext(timeout: Duration, predicate: impl Fn(&Packet) -> bool + Send + 'static) -> Self {
        Self { encrypt: Some(false), predicate: Some(Box::new(predicate)), ..Self::new(timeout) }
    }
}

fn disconnected() -> NalixError {
    NalixError::new(StatusCode::Cancelled, "Disconnected").with_reason(ProtocolReason::CANCELLED)
}

fn not_connected() -> NalixError {
    NalixError::new(StatusCode::Unavailable, "The session is not connected")
}

struct LinkHandler {
    core: Weak<Core>,
    link: u64,
}

impl ConnectionHandler for LinkHandler {
    fn on_frame(&self, frame: &[u8]) {
        if let Some(core) = self.core.upgrade() {
            core.on_frame(self.link, frame);
        }
    }

    fn on_lost(&self, error: NalixError) {
        if let Some(core) = self.core.upgrade() {
            core.on_lost(self.link, error);
        }
    }
}
