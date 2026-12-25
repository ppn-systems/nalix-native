use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use super::connection::{Connection, ConnectionHandler, Queued};
use super::event_dispatcher::{Event, EventDispatcher};
use super::frame_transport::{self, FrameTransport};
use super::packet_routes::PacketRoutes;
use super::pending_requests::{PendingRequests, Predicate};
use super::socket::timed_out;
use super::{keep_alive, reconnect, spawn};
use crate::abstractions::networking::packets::{Packet, PacketHeader};
use crate::abstractions::networking::protocols::{ControlType, ProtocolReason};
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::codec::protocol_frames::{ControlMessage, Directive};
use crate::codec::transforms::frame_pipeline::{self, Encryption};
use crate::sdk::options::SessionOptions;
use crate::sdk::transport::cancel_token;
use crate::sdk::transport::{CancelToken, ConnectivityState, SessionState};

/// Bound of the closing handshake, the one Nalix hosts use.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
/// Bytes of payload up to which a caller that waits for the reply writes the request itself. That saves waking a thread;
/// for larger requests the measured time was longer.
const WRITE_NOW_LIMIT: usize = 16 * 1024;
/// Stands for no limit where one is added to the clock.
const A_YEAR: Duration = Duration::from_secs(365 * 24 * 60 * 60);

struct Link {
    id: u64,
    connection: Connection,
    authenticated: bool,
    /// It is to be authenticated before it carries anything else. False for one that `connect` alone opened.
    reserved: bool,
    /// An authentication has begun on it. Hosts refuse a second one, and an answer to the first may still arrive.
    spent: bool,
    switch: Option<PendingSwitch>,
}

/// A switch of key or cipher that the server has not acknowledged, see [`Core::lock_to_send`].
struct PendingSwitch {
    sequence_id: u16,
    /// When the wait for the acknowledgement ends.
    until: Instant,
}

impl PendingSwitch {
    fn is_acknowledged_by(&self, packet: &Packet) -> bool {
        packet.header.sequence_id == self.sequence_id
            && ControlMessage::from_packet(packet).is_some_and(|message| {
                matches!(message.control_type, ControlType::SESSION_REKEY_ACK | ControlType::CIPHER_UPDATE_ACK)
            })
    }
}

struct Recovery {
    thread: Option<ThreadId>,
}

/// A thread that authenticates the session, see [`Core::take_turn`].
struct Negotiation {
    thread: ThreadId,
    /// The one it began under, see [`Shared::epoch`].
    epoch: u64,
    /// Requests of other threads wait until it is over.
    reserved: bool,
}

struct Shared {
    state: SessionState,
    connectivity: ConnectivityState,
    link: Option<Link>,
    /// Whether a thread is opening the connection.
    connecting: bool,
    /// Counts disconnect() calls: whatever began under an older epoch must not publish its result.
    epoch: u64,
    /// Set while auto-reconnect is at work.
    recovery: Option<Recovery>,
    /// Why the last recovery ended without success.
    recovery_error: Option<NalixError>,
    negotiation: Option<Negotiation>,
    /// The session was to be authenticated at some time. Outlives the key, which a failed handshake clears: a reconnect
    /// must not pass off a plaintext connection as recovered.
    requires_authentication: bool,
    /// How many callers are replacing the connection themselves, see [`LinkReplacement`].
    replacements: u32,
    /// Why the connection ended meanwhile, if it did.
    unreported_loss: Option<NalixError>,
}

impl Shared {
    /// Whether a recovery is running and the caller is not part of it.
    fn is_recovering_elsewhere(&self) -> bool {
        self.recovery.as_ref().is_some_and(|r| r.thread != Some(std::thread::current().id()))
    }

    fn is_negotiating_elsewhere(&self) -> bool {
        self.negotiation.as_ref().is_some_and(|n| n.thread != std::thread::current().id())
    }

    /// Whether disconnect() has ended the authentication the caller is at. What that still sends would go to the next
    /// connection.
    fn is_over_for_caller(&self) -> bool {
        self.negotiation.as_ref().is_some_and(|n| n.epoch != self.epoch) && !self.is_negotiating_elsewhere()
    }

    /// Whether a running authentication keeps the connection to itself.
    fn is_reserved(&self) -> bool {
        self.negotiation.as_ref().is_some_and(|n| n.reserved && n.epoch == self.epoch)
    }

    /// Whether requests of the caller have to wait until somebody else has authenticated the session.
    fn is_held_back(&self) -> bool {
        self.is_recovering_elsewhere()
            || (self.is_reserved() && self.is_negotiating_elsewhere() && !self.is_authenticated())
    }

    /// Whether the caller must not use the connection because its authentication failed or is still to come.
    fn is_closed_to_caller(&self) -> bool {
        let unfinished = self.link.as_ref().is_some_and(|l| l.reserved && !l.authenticated);
        unfinished && (self.negotiation.is_none() || self.is_negotiating_elsewhere())
    }

    fn is_authenticated(&self) -> bool {
        self.link.as_ref().is_some_and(|l| l.authenticated)
    }

    /// Until when encrypted frames have to wait for a switch of key or cipher, if they do.
    fn switch_ends(&self) -> Option<Instant> {
        self.link.as_ref()?.switch.as_ref().map(|s| s.until).filter(|until| *until > Instant::now())
    }

    /// Makes the switch that the request with this sequence id, the last frame so far, asked the server for.
    fn begin_switch(&mut self, sequence_id: u16, timeout: Duration, switch: impl FnOnce(&mut SessionState)) {
        switch(&mut self.state);
        if let Some(link) = &mut self.link {
            link.switch = Some(PendingSwitch { sequence_id, until: Instant::now() + timeout.min(A_YEAR) });
        }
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

    /// Waits until `keep_waiting` is false, `timeout` passed or `cancel` is cancelled. Also returns whether it still held
    /// at the end.
    fn wait_while(
        self: &Arc<Self>,
        timeout: Option<Duration>,
        cancel: Option<&CancelToken>,
        mut keep_waiting: impl FnMut(&Shared) -> bool,
    ) -> (MutexGuard<'_, Shared>, bool) {
        let _wakes = cancel.map(|token| {
            let signal = self.clone();
            token.on_cancel(move || signal.notify())
        });
        let deadline = timeout.and_then(|t| Instant::now().checked_add(t));
        let mut shared = self.lock();
        while keep_waiting(&shared) {
            if cancel.is_some_and(CancelToken::is_cancelled) {
                return (shared, true);
            }
            shared = match deadline {
                None => self.changed.wait(shared).unwrap_or_else(|e| e.into_inner()),
                Some(deadline) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return (shared, true);
                    }
                    self.changed.wait_timeout(shared, left).unwrap_or_else(|e| e.into_inner()).0
                }
            };
        }
        (shared, false)
    }

    fn notify(&self) {
        let _shared = self.lock(); // so that no thread is between its check and its wait
        self.changed.notify_all();
    }

    /// Sleeps for `duration`; returns false early when connection `link` is gone.
    pub fn sleep_while_linked(self: &Arc<Self>, link: u64, duration: Duration) -> bool {
        self.wait_while(Some(duration), None, |s| s.link.as_ref().is_some_and(|l| l.id == link)).1
    }

    /// Sleeps for `duration` or until `cancel` is cancelled; returns false early when the session was disconnected.
    pub fn sleep_while_epoch(self: &Arc<Self>, epoch: u64, duration: Duration, cancel: Option<&CancelToken>) -> bool {
        self.wait_while(Some(duration), cancel, |s| s.epoch == epoch).1
    }
}

/// The state machine behind a session: which connection is current, under which key frames travel, and who is told.
///
/// Everything mutable sits behind one lock. Encoding and queueing a frame happen under it, so envelope sequence numbers
/// leave in order and a key switch falls exactly between two frames. No callback runs while it is held. The pending
/// requests and the routes have their own locks, which are only ever taken after this one.
pub struct Core {
    pub options: SessionOptions,
    /// Trusted besides those in `options`.
    pub root_certificates: Mutex<Vec<Vec<u8>>>,
    pub events: EventDispatcher,
    pub routes: Arc<PacketRoutes>,
    pending: PendingRequests,
    signal: Arc<Signal>,
    next_sequence: AtomicU16,
    /// The id of the newest connection; they count from 1.
    newest_link: AtomicU64,
    this: Weak<Core>,
}

impl Core {
    pub fn new(options: SessionOptions, state: SessionState) -> Result<Arc<Self>> {
        let events = EventDispatcher::start()?;
        let shared = Shared {
            state,
            connectivity: ConnectivityState::Idle,
            link: None,
            connecting: false,
            epoch: 0,
            recovery: None,
            recovery_error: None,
            negotiation: None,
            requires_authentication: false,
            replacements: 0,
            unreported_loss: None,
        };
        Ok(Arc::new_cyclic(|this| Self {
            options,
            root_certificates: Mutex::default(),
            events,
            routes: Arc::default(),
            pending: PendingRequests::default(),
            signal: Arc::new(Signal { shared: Mutex::new(shared), changed: Condvar::new() }),
            next_sequence: AtomicU16::new(0),
            newest_link: AtomicU64::new(0),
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

    /// Fails when the session was disconnected since `epoch` or has lost its connection.
    pub fn check_connected(&self, epoch: u64) -> Result<()> {
        let shared = self.lock();
        match shared.link {
            _ if shared.epoch != epoch => Err(disconnected()),
            None => Err(not_connected()),
            Some(_) => Ok(()),
        }
    }

    /// Whether a handshake or resume is running or, during a recovery, still to come.
    pub fn is_authenticating(&self) -> bool {
        let shared = self.lock();
        shared.negotiation.is_some() || (shared.recovery.is_some() && !shared.is_authenticated())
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
    pub fn connect(&self, epoch: Option<u64>, cancel: Option<&CancelToken>) -> Result<()> {
        let (started, recovering) = {
            let shared = self.lock();
            (epoch.unwrap_or(shared.epoch), epoch.is_none() && shared.is_recovering_elsewhere())
        };
        if recovering {
            return self.wait_until_ready(Some(self.options.connect_timeout), cancel);
        }
        let disconnected = || {
            NalixError::new(StatusCode::Cancelled, "Disconnected while connecting")
                .with_reason(ProtocolReason::CANCELLED)
        };

        {
            // One at a time; the others then find the connection open.
            let (mut shared, _) = self.signal.wait_while(None, cancel, |s| s.epoch == started && s.connecting);
            if shared.epoch != started {
                return Err(disconnected());
            }
            cancel_token::check(cancel)?;
            if shared.link.is_some() {
                return Ok(());
            }
            shared.connecting = true;
            self.set_connectivity(&mut shared, ConnectivityState::Connecting);
        }
        let transport = self.open_transport(started, cancel);

        let mut shared = self.lock();
        shared.connecting = false;
        self.signal.changed.notify_all();
        if shared.epoch != started {
            return Err(disconnected());
        }
        let id = self.newest_link.fetch_add(1, Ordering::SeqCst) + 1;
        let handler = Box::new(LinkHandler { core: self.this.clone(), link: id });
        // The I/O thread may deliver a frame at once; it waits for this lock and then finds its link in place.
        match transport.and_then(|t| Connection::start(t, handler)) {
            Ok(connection) => {
                let reserved = shared.is_reserved();
                shared.link = Some(Link { id, connection, authenticated: false, reserved, spent: false, switch: None });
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

    /// Opens the transport on a thread of its own, because neither a name lookup nor the blocking handshakes can be
    /// interrupted. The caller stops waiting when the epoch changes or it is cancelled; the thread then drops what it
    /// opened.
    fn open_transport(&self, epoch: u64, cancel: Option<&CancelToken>) -> Result<Box<dyn FrameTransport>> {
        let mut options = self.options.clone();
        options
            .extra_root_certificates
            .extend(self.root_certificates.lock().unwrap_or_else(|e| e.into_inner()).clone());
        // The thread may outlive the session; what these hold must not.
        (options.on_server_key_trusted, options.on_resumed, options.on_reauthenticate) = (None, None, None);
        let timeout = options.connect_timeout;
        let deadline = Instant::now() + timeout;

        let (sender, opened) = sync_channel(1);
        let signal = self.signal();
        spawn("nalix-connect", move || {
            let _ = sender.send(frame_transport::open(&options, deadline));
            signal.notify();
        })?;
        let mut transport = None;
        drop(self.signal.wait_while(Some(timeout), cancel, |shared| {
            transport = transport.take().or_else(|| opened.try_recv().ok());
            shared.epoch == epoch && transport.is_none()
        }));
        cancel_token::check(cancel)?;
        transport.unwrap_or_else(|| Err(timed_out()))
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
            let unreported = shared.unreported_loss.take();
            if link.is_some() || unreported.is_some() {
                self.events.emit(Event::Disconnected(error));
            }
            link
        };
        if let Some(link) = link {
            link.connection.close(CLOSE_TIMEOUT);
        }
    }

    /// While the result lives, a lost connection is neither reported nor recovered: the caller is about to replace it.
    /// Counterpart of SuppressDisconnects in the C# SDK.
    pub fn replace_link(&self) -> LinkReplacement<'_> {
        self.lock().replacements += 1;
        LinkReplacement(self)
    }

    /// Replaces a connection that cannot be authenticated any more, without the effects of an intentional disconnect.
    pub fn reopen(&self, epoch: u64, cancel: Option<&CancelToken>) -> Result<()> {
        let link = {
            let mut shared = self.lock();
            let link = if shared.epoch == epoch { shared.link.take() } else { None };
            if link.is_some() {
                let error = NalixError::new(StatusCode::Unavailable, "The connection was not authenticated");
                shared.unreported_loss = Some(error.with_reason(ProtocolReason::NETWORK_ERROR));
            }
            link
        };
        drop(link);
        self.connect(Some(epoch), cancel)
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
            if shared.replacements > 0 {
                shared.unreported_loss = Some(error);
                (lost, None)
            } else {
                (lost, self.report_loss(&mut shared, error))
            }
        };
        drop(lost);
        self.recover(recover);
    }

    /// Returns the epoch when a recovery has to be started.
    fn report_loss(&self, shared: &mut Shared, error: NalixError) -> Option<u64> {
        self.events.emit(Event::Disconnected(error));
        // A drop during a recovery makes the running attempt fail; it must not start a second recovery.
        if !self.options.auto_reconnect || shared.recovery.is_some() {
            return None;
        }
        shared.recovery = Some(Recovery { thread: None });
        shared.recovery_error = None;
        Some(shared.epoch)
    }

    fn recover(&self, epoch: Option<u64>) {
        if let (Some(epoch), Some(core)) = (epoch, self.this.upgrade()) {
            reconnect::start(&core, epoch);
        }
    }

    fn fail_waiting(&self, error: &NalixError) {
        self.pending.fail_all(error);
        self.routes.fail_all(error);
    }

    /// Drops the connection of a failed reconnect attempt, but not one that was opened after a disconnect().
    pub fn drop_link(&self, epoch: u64, error: &NalixError) {
        let id = {
            let shared = self.lock();
            shared.link.as_ref().filter(|_| shared.epoch == epoch).map(|l| l.id)
        };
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

    /// Declares the session recovered. Returns false when its connection is gone again or not authenticated.
    pub fn finish_recovery(&self, epoch: u64) -> bool {
        let mut shared = self.lock();
        let Some(link) = shared.link.as_ref().filter(|_| shared.epoch == epoch) else {
            return false;
        };
        if link.authenticated {
            self.events.emit(Event::Ready);
        } else if shared.requires_authentication {
            return false; // a hook connected again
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

    /// Waits until requests of the caller may be sent, that is for a running auto-reconnect or authentication, then
    /// reports whether the session is connected.
    pub fn wait_until_ready(&self, timeout: Option<Duration>, cancel: Option<&CancelToken>) -> Result<()> {
        let epoch = self.epoch();
        let (shared, timed_out) = self.signal.wait_while(timeout, cancel, |s| s.epoch == epoch && s.is_held_back());
        cancel_token::check(cancel)?;
        if shared.epoch != epoch {
            return Err(disconnected());
        }
        if timed_out {
            return Err(NalixError::new(StatusCode::Unavailable, "The session did not reconnect in time"));
        }
        match (&shared.link, &shared.recovery_error) {
            (Some(_), _) if shared.is_closed_to_caller() => Err(not_authenticated()),
            (Some(_), _) => Ok(()),
            (None, Some(error)) => Err(error.clone()),
            (None, None) => Err(not_connected()),
        }
    }

    // ---- Authentication ----------------------------------------------------------------------------------------------

    pub fn is_authenticated(&self) -> bool {
        self.lock().is_authenticated()
    }

    /// An authentication begins on the connection whose id this returns. From now on a reconnect has to authenticate.
    pub fn begin_authentication(&self) -> Option<u64> {
        let mut shared = self.lock();
        shared.requires_authentication = true;
        shared.link.as_mut().map(|link| {
            link.spent = true;
            link.id
        })
    }

    /// Whether an earlier authentication on the connection failed or was cancelled.
    pub fn is_spent(&self) -> bool {
        self.lock().link.as_ref().is_some_and(|l| l.spent && !l.authenticated)
    }

    pub fn requires_authentication(&self) -> bool {
        let shared = self.lock();
        shared.requires_authentication || shared.state.can_resume() || shared.state.is_encrypted()
    }

    /// Waits until no other thread authenticates the session, then keeps others from it until the result is dropped, for
    /// exchanges of two threads would mix. Keep-alive pings pause meanwhile.
    ///
    /// With `reserve`, requests of other threads wait too, and it first lets a running recovery finish: that needs a turn
    /// itself. Whoever has a turn therefore must neither wait for a recovery nor call the application.
    pub fn take_turn(
        &self,
        epoch: u64,
        timeout: Option<Duration>,
        reserve: bool,
        cancel: Option<&CancelToken>,
    ) -> Result<Turn<'_>> {
        let (mut shared, timed_out) = self.signal.wait_while(timeout, cancel, |s| {
            s.epoch == epoch && (s.is_negotiating_elsewhere() || (reserve && s.is_recovering_elsewhere()))
        });
        cancel_token::check(cancel)?;
        if shared.epoch != epoch {
            return Err(disconnected());
        }
        if timed_out {
            return Err(NalixError::new(StatusCode::Unavailable, "Another thread is still authenticating the session"));
        }
        shared.negotiation = Some(Negotiation { thread: std::thread::current().id(), epoch, reserved: reserve });
        shared.requires_authentication |= reserve;
        if let Some(link) = &mut shared.link {
            link.reserved |= reserve;
        }
        Ok(Turn(self))
    }

    /// Connection `link` is authenticated. During a recovery the event waits for the hooks.
    pub fn mark_authenticated(&self, link: Option<u64>) {
        let mut shared = self.lock();
        let Some(link) = shared.link.as_mut().filter(|l| Some(l.id) == link) else { return };
        link.authenticated = true;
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
    pub fn stamp(&self, mut packet: Packet) -> Packet {
        if packet.header.sequence_id == 0 {
            packet.header.sequence_id = self.next_sequence_id();
        }
        packet
    }

    /// Encodes and queues a frame.
    pub fn transmit(&self, packet: &Packet, encrypt: Option<bool>, cancel: Option<&CancelToken>) -> Result<()> {
        let mut shared = self.lock_to_send(encrypt, None, cancel)?;
        let queued = self.queue(&mut shared, packet, encrypt, false)?;
        drop(shared);
        queued.hand_over();
        Ok(())
    }

    /// Hosts make a switch of key or cipher when they get to the request, not when they read it, and cannot decrypt what
    /// arrives in between. So encrypted frames wait here until it is acknowledged, but not longer than `timeout`.
    fn lock_to_send(
        &self,
        encrypt: Option<bool>,
        timeout: Option<Duration>,
        cancel: Option<&CancelToken>,
    ) -> Result<MutexGuard<'_, Shared>> {
        let deadline = timeout.and_then(|t| Instant::now().checked_add(t));
        let mut shared = self.lock();
        let epoch = shared.epoch;
        while let Some(ends) = shared.switch_ends().filter(|_| encrypt != Some(false)) {
            drop(shared);
            let left = deadline.map_or(ends, |d| d.min(ends)).saturating_duration_since(Instant::now());
            shared = self.signal.wait_while(Some(left), cancel, |s| s.switch_ends().is_some()).0;
            cancel_token::check(cancel)?;
            if shared.epoch != epoch {
                return Err(disconnected());
            }
            if deadline.is_some_and(|d| d <= Instant::now()) && shared.switch_ends().is_some() {
                let text = "The server has not acknowledged the new key or cipher in time";
                return Err(NalixError::new(StatusCode::DeadlineExceeded, text));
            }
        }
        Ok(shared)
    }

    fn queue(&self, shared: &mut Shared, packet: &Packet, encrypt: Option<bool>, keep_alive: bool) -> Result<Queued> {
        if shared.is_over_for_caller() {
            return Err(disconnected());
        }
        if shared.is_held_back() && !(keep_alive && shared.is_authenticated()) {
            return Err(not_connected()); // not authenticated yet, or not logged in
        }
        if shared.is_closed_to_caller() && !keep_alive {
            return Err(not_authenticated());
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
        link.connection.send(bytes)
    }

    /// One attempt of a request.
    pub fn exchange(&self, packet: &Packet, options: Exchange, cancel: Option<&CancelToken>) -> Result<Packet> {
        let link = self.newest_link.load(Ordering::SeqCst);
        let reply = self.pending.register(link, packet.header.sequence_id, packet.header.opcode, options.predicate);
        let _wakes = cancel.map(|token| token.on_cancel(reply.canceller()));
        cancel_token::check(cancel)?;
        let mut shared = self.lock_to_send(options.encrypt, Some(options.timeout), cancel)?;
        let queued = self.queue(&mut shared, packet, options.encrypt, options.keep_alive)?;
        if let Some(switch) = options.switch {
            shared.begin_switch(packet.header.sequence_id, options.timeout, switch);
        }
        drop(shared);
        if packet.payload.len() <= WRITE_NOW_LIMIT {
            queued.write_now();
        } else {
            queued.hand_over();
        }
        reply.wait(options.timeout)
    }

    fn on_frame(&self, link: u64, bytes: &[u8]) {
        let decoded = {
            let mut guard = self.lock();
            let shared = &mut *guard;
            let Some(link) = shared.link.as_mut().filter(|l| l.id == link) else { return };
            let decoded = decode(&mut shared.state, bytes);
            if link.switch.as_ref().is_some_and(|s| decoded.as_ref().is_ok_and(|p| s.is_acknowledged_by(p))) {
                link.switch = None;
                shared.state.suite_unconfirmed = false;
                self.signal.changed.notify_all();
            }
            decoded
        };
        match decoded {
            Ok(packet) => self.route(link, packet),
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

    fn route(&self, link: u64, packet: Packet) {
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
        if let Some(packet) = self.pending.resolve(link, packet).err().and_then(|p| self.routes.deliver(p)) {
            self.events.emit(Event::Packet(packet));
        }
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        // Other threads may hold the signal, so the connection does not end by itself. What was sent still leaves.
        let link = self.lock().link.take();
        self.signal.changed.notify_all();
        if let Some(link) = link {
            link.connection.release(CLOSE_TIMEOUT);
        }
        // Channels and streams may outlive the session; they must not wait for it for ever.
        self.routes.fail_all(&disconnected());
    }
}

/// See [`Core::take_turn`].
pub struct Turn<'a>(&'a Core);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.lock().negotiation = None;
        self.0.signal.changed.notify_all();
    }
}

/// See [`Core::replace_link`].
pub struct LinkReplacement<'a>(&'a Core);

impl Drop for LinkReplacement<'_> {
    /// When the connection was not replaced, its loss counts after all.
    fn drop(&mut self) {
        let recover = {
            let mut shared = self.0.lock();
            shared.replacements -= 1;
            if shared.replacements > 0 {
                return;
            }
            let loss = shared.unreported_loss.take().filter(|_| shared.link.is_none());
            loss.and_then(|error| self.0.report_loss(&mut shared, error))
        };
        self.0.recover(recover);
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

/// Changes the session to another key or cipher.
type Switch = Box<dyn FnOnce(&mut SessionState)>;

/// Parameters of [`Core::exchange`].
pub struct Exchange {
    pub timeout: Duration,
    pub encrypt: Option<bool>,
    pub predicate: Option<Predicate>,
    /// For a request to switch key or cipher: makes the switch before any later frame is encoded.
    pub switch: Option<Switch>,
    /// A keep-alive ping also passes while the hooks of a reconnect run.
    pub keep_alive: bool,
}

impl Exchange {
    pub fn new(timeout: Duration) -> Self {
        Self { timeout, encrypt: None, predicate: None, switch: None, keep_alive: false }
    }

    /// A plaintext protocol exchange answered by the first packet `predicate` accepts.
    pub fn plaintext(timeout: Duration, predicate: impl Fn(&Packet) -> bool + Send + 'static) -> Self {
        Self { encrypt: Some(false), predicate: Some(Box::new(predicate)), ..Self::new(timeout) }
    }
}

pub fn disconnected() -> NalixError {
    NalixError::new(StatusCode::Cancelled, "Disconnected").with_reason(ProtocolReason::CANCELLED)
}

fn not_connected() -> NalixError {
    NalixError::new(StatusCode::Unavailable, "The session is not connected")
}

fn not_authenticated() -> NalixError {
    NalixError::new(StatusCode::Unavailable, "The connection is not authenticated")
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

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn a_failed_recovery_leaves_the_connection_after_a_disconnect_alone() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let options = SessionOptions::new(format!("tcp://{}", listener.local_addr().unwrap()));
        let core = Core::new(options, SessionState::default()).unwrap();
        let recovering = core.epoch();
        core.disconnect();
        core.connect(None, None).unwrap();
        core.drop_link(recovering, &not_connected());
        assert!(core.is_connected());
        core.drop_link(core.epoch(), &not_connected());
        assert!(!core.is_connected());
    }

    /// Its thread may be delivering a packet at the moment the connection is replaced.
    #[test]
    fn a_connection_that_was_replaced_answers_nothing() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let options = SessionOptions::new(format!("tcp://{}", listener.local_addr().unwrap()));
        let core = Core::new(options, SessionState::default()).unwrap();
        core.connect(None, None).unwrap();
        core.reopen(core.epoch(), None).unwrap();
        let (_, mut peer) = (listener.accept().unwrap(), listener.accept().unwrap().0);
        let reply = std::thread::scope(|scope| {
            let request = scope.spawn(|| {
                let any = Exchange::plaintext(Duration::from_secs(5), |p| p.opcode() == 2);
                core.exchange(&Packet::new(1, b"").with_sequence_id(1), any, None)
            });
            peer.read_exact(&mut [0; 8]).unwrap();
            core.route(1, Packet::new(2, b"of the first connection"));
            core.route(2, Packet::new(2, b"of the second"));
            request.join().unwrap()
        });
        assert_eq!(reply.unwrap().payload, b"of the second");
    }
}
