use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::extensions::channel::{self, PacketChannel};
use super::extensions::handshake::{self, HandshakeResult};
use super::extensions::resume::{self, ConnectOutcome};
use super::extensions::stream::{self, PacketStream, StreamPart, StreamShape};
use super::extensions::time_sync::{self, TimeSyncResult};
use super::extensions::{key_rotation, request};
use super::internal::core::Core;
use super::internal::event_dispatcher::{Event, Subscription};
use super::{ConnectivityState, SessionState};
use crate::abstractions::networking::packets::Packet;
use crate::abstractions::networking::protocols::{ControlType, ProtocolReason};
use crate::abstractions::security::CipherSuiteType;
use crate::abstractions::status::{NalixError, Result};
use crate::codec::protocol_frames::ControlMessage;
use crate::sdk::options::{CollectOptions, RequestOptions, SessionOptions, StreamOptions};

/// A client session. Calls block; clones share the session and may be used from any thread, so concurrent requests are
/// a matter of threads. Dropping the last clone closes the connection.
///
/// Counterpart of Nalix.SDK.Transport.TransportSession.
#[derive(Clone)]
pub struct Session {
    pub(super) core: Arc<Core>,
}

impl Session {
    pub fn new(options: SessionOptions) -> Result<Self> {
        Self::with_state(options, SessionState::default())
    }

    /// Continues a session: `state` comes from [`state`](Self::state) of a session that is no longer connected.
    pub fn with_state(options: SessionOptions, state: SessionState) -> Result<Self> {
        Core::new(options, state).map(Self::from_core)
    }

    pub(crate) fn from_core(core: Arc<Core>) -> Self {
        Self { core }
    }

    // ---- Connection ----

    /// Opens the transport only. Most callers want [`connect_with_resume`](Self::connect_with_resume): hosts close
    /// connections that do not authenticate in time.
    pub fn connect(&self) -> Result<()> {
        self.core.connect(None)
    }

    /// Connects and authenticates: resumes the session when there is one, otherwise runs the handshake.
    pub fn connect_with_resume(&self) -> Result<ConnectOutcome> {
        resume::connect_with_resume(&self.core, None)
    }

    pub fn handshake(&self) -> Result<HandshakeResult> {
        handshake::handshake(&self.core)
    }

    /// Resumes on an open connection. NONE means resumed; anything else says why not.
    pub fn resume(&self) -> Result<ProtocolReason> {
        resume::resume(&self.core)
    }

    /// Waits for a running auto-reconnect, authentication included, then reports whether the session is connected.
    pub fn wait_until_ready(&self, timeout: Option<Duration>) -> Result<()> {
        self.core.wait_until_ready(timeout)
    }

    /// Closes the connection in an orderly way, within 2 seconds, and stops auto-reconnect. Pending requests fail with
    /// CANCELLED. The session can connect and resume again.
    pub fn disconnect(&self) {
        self.core.disconnect();
    }

    /// Tells the server the reason, then disconnects.
    pub fn disconnect_gracefully(&self, reason: ProtocolReason) {
        let _ = self.send_control(ControlType::DISCONNECT, reason);
        self.disconnect();
    }

    pub fn is_connected(&self) -> bool {
        self.core.is_connected()
    }

    pub fn connectivity(&self) -> ConnectivityState {
        self.core.connectivity()
    }

    /// A copy of the cryptographic state, for example to resume from another session object later.
    pub fn state(&self) -> SessionState {
        self.core.with_state(|s| s.clone())
    }

    // ---- Packets ----

    /// Queues a packet and returns its sequence id. It is compressed and encrypted as the session is set up.
    pub fn send(&self, packet: &Packet) -> Result<u16> {
        let packet = self.core.stamp(packet);
        self.core.transmit(&packet, None, |_| {})?;
        Ok(packet.header.sequence_id)
    }

    /// [`send`](Self::send) with a say in whether the packet is encrypted.
    pub fn send_with(&self, packet: &Packet, encrypt: bool) -> Result<u16> {
        let packet = self.core.stamp(packet);
        self.core.transmit(&packet, Some(encrypt), |_| {})?;
        Ok(packet.header.sequence_id)
    }

    /// Sends a SYSTEM_CONTROL frame, unencrypted as the protocol wants it.
    pub fn send_control(&self, control_type: ControlType, reason: ProtocolReason) -> Result<u16> {
        self.send_with(&ControlMessage::new(control_type, reason).to_packet(), false)
    }

    /// Sends a packet and waits for the reply with the same sequence id.
    pub fn request(&self, packet: &Packet, options: &RequestOptions) -> Result<Packet> {
        request::request(&self.core, packet, options, None)
    }

    /// Sends a packet and waits for the first one `matches` accepts, for replies that do not echo the sequence id.
    pub fn request_matching(
        &self,
        packet: &Packet,
        options: &RequestOptions,
        matches: impl Fn(&Packet) -> bool + Send + Sync + 'static,
    ) -> Result<Packet> {
        request::request(&self.core, packet, options, Some(Arc::new(matches)))
    }

    /// Sends a request that many packets answer. `is_end` tells the last one, which is delivered too.
    pub fn stream(
        &self,
        packet: &Packet,
        options: &StreamOptions,
        is_end: impl Fn(&Packet) -> bool + Send + 'static,
    ) -> Result<PacketStream> {
        stream::stream(&self.core, packet, options, StreamShape { opcode: None, decode: Ok, is_end: Box::new(is_end) })
    }

    /// Receives a whole [`stream`](Self::stream) and asks again when it did not complete in time. For requests that
    /// may be repeated.
    pub fn collect_stream(
        &self,
        packet: &Packet,
        options: &CollectOptions,
        is_end: impl Fn(&Packet) -> bool + Send + Sync + 'static,
    ) -> Result<Vec<Packet>> {
        let is_end = Arc::new(is_end);
        stream::collect(&self.core, packet, options, || {
            let is_end = is_end.clone();
            StreamShape { opcode: None, decode: Ok, is_end: Box::new(move |p| is_end(p)) }
        })
    }

    /// Sends a request that is answered by a header packet and one stream per entry of `parts`. The header and every
    /// stream get `timeout` of their own.
    pub fn request_with_streams(
        &self,
        packet: &Packet,
        header_opcode: u16,
        parts: &[StreamPart<'_>],
        timeout: Duration,
    ) -> Result<(Packet, Vec<Vec<Packet>>)> {
        stream::request_with_streams(&self.core, packet, header_opcode, parts, timeout)
    }

    /// Waits for a packet that answers no request. One that arrives before the call is missed; use a
    /// [`channel`](Self::channel) opened beforehand if that can happen.
    pub fn wait_for(&self, matches: impl Fn(&Packet) -> bool + Send + 'static, timeout: Duration) -> Result<Packet> {
        channel::wait_for(&self.core, matches, timeout)
    }

    /// Queues packets with this opcode that answer no request, for reading on a thread of your choice. When `capacity`
    /// packets are waiting the oldest is dropped; None sets no limit.
    pub fn channel(&self, opcode: u16, capacity: Option<usize>) -> PacketChannel {
        channel::channel(&self.core, opcode, capacity, Ok)
    }

    // ---- Protocol ----

    pub fn ping(&self, timeout: Duration) -> Result<Duration> {
        time_sync::ping(&self.core, timeout)
    }

    pub fn sync_time(&self, timeout: Duration) -> Result<TimeSyncResult> {
        time_sync::sync_time(&self.core, timeout)
    }

    /// Moves to a new session key.
    pub fn rekey(&self, timeout: Duration) -> Result<()> {
        key_rotation::rekey(&self.core, timeout)
    }

    /// Switches between ChaCha20-Poly1305 and Salsa20-Poly1305.
    pub fn update_cipher(&self, suite: CipherSuiteType, timeout: Duration) -> Result<()> {
        key_rotation::update_cipher(&self.core, suite, timeout)
    }

    // ---- Events: callbacks run one at a time on one background thread and may block or make requests ----

    /// Packets that answer no request, all opcodes.
    pub fn on_packet(&self, callback: impl Fn(&Packet) + Send + Sync + 'static) -> Subscription {
        self.core.events.subscribe(move |event| {
            if let Event::Packet(packet) = event {
                callback(packet);
            }
        })
    }

    /// Packets with this opcode that answer no request.
    pub fn on(&self, opcode: u16, callback: impl Fn(&Packet) + Send + Sync + 'static) -> Subscription {
        self.on_packet(move |packet| {
            if packet.opcode() == opcode {
                callback(packet);
            }
        })
    }

    /// The next packet with this opcode that answers no request.
    pub fn once(&self, opcode: u16, callback: impl FnOnce(&Packet) + Send + 'static) -> Subscription {
        let callback = Mutex::new(Some(callback));
        self.on(opcode, move |packet| {
            let callback = callback.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(callback) = callback {
                callback(packet);
            }
        })
    }

    /// A connection ended, with the reason; CANCELLED when it was asked for. Failed attempts to connect do not count.
    pub fn on_disconnected(&self, callback: impl Fn(&NalixError) + Send + Sync + 'static) -> Subscription {
        self.core.events.subscribe(move |event| {
            if let Event::Disconnected(error) = event {
                callback(error);
            }
        })
    }

    pub fn on_state_change(&self, callback: impl Fn(ConnectivityState) + Send + Sync + 'static) -> Subscription {
        self.core.events.subscribe(move |event| {
            if let Event::State(state) = event {
                callback(*state);
            }
        })
    }

    /// Inbound frames that were dropped: undecodable or replayed.
    pub fn on_error(&self, callback: impl Fn(&NalixError) + Send + Sync + 'static) -> Subscription {
        self.core.events.subscribe(move |event| {
            if let Event::Error(error) = event {
                callback(error);
            }
        })
    }

    /// The session became authenticated: by handshake, resume or a completed reconnect.
    pub fn on_ready(&self, callback: impl Fn() + Send + Sync + 'static) -> Subscription {
        self.core.events.subscribe(move |event| {
            if let Event::Ready = event {
                callback();
            }
        })
    }

    /// Disconnects, removes all callbacks and waits for a running one to return.
    pub(crate) fn shut_down(&self) {
        self.disconnect();
        self.core.events.silence(Duration::MAX);
    }
}
