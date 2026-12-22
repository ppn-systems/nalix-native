use std::sync::Arc;
use std::time::Duration;

use super::extensions::handshake::{self, HandshakeResult};
use super::extensions::resume::{self, ConnectOutcome};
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
use crate::sdk::options::{RequestOptions, SessionOptions};

/// A client session. Calls block; clones share the session and may be used from any thread, so concurrent requests are
/// a matter of threads. Dropping the last clone closes the connection.
///
/// Counterpart of Nalix.SDK.Transport.TransportSession.
#[derive(Clone)]
pub struct Session {
    core: Arc<Core>,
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
        let _ = self.send(&ControlMessage::new(ControlType::DISCONNECT, reason).to_packet());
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

    /// Sends a packet and waits for the reply with the same sequence id.
    pub fn request(&self, packet: &Packet, options: &RequestOptions) -> Result<Packet> {
        request::request(&self.core, packet, options)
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
