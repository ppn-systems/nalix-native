use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::extensions::channel::{self, PacketChannel};
use super::extensions::handshake::{self, HandshakeResult};
use super::extensions::key_rotation;
use super::extensions::request::{self, Matcher};
use super::extensions::resume::{self, ConnectOutcome};
use super::extensions::stream::{self, PacketStream, StreamPart, StreamShape};
use super::extensions::time_sync::{self, TimeSyncResult};
use super::internal::caller::Caller;
use super::internal::core::Core;
use super::internal::event_dispatcher::{Event, Subscription};
use super::internal::websocket_transport;
use super::{CancelToken, ConnectivityState, SessionState};
use crate::abstractions::networking::message::{FromPacket, StreamMessage, ToPacket};
use crate::abstractions::networking::packets::Packet;
use crate::abstractions::networking::protocols::{ControlType, ProtocolReason};
use crate::abstractions::security::CipherSuiteType;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::codec::protocol_frames::ControlMessage;
use crate::sdk::options::{CollectOptions, RequestOptions, SessionOptions, StreamOptions};

/// A client session. Calls block; clones share the session and may be used from any thread, so concurrent requests are
/// a matter of threads. Dropping the last clone closes the connection in the background, after what was sent has left;
/// before the process exits call [`disconnect`](Self::disconnect), which waits for that.
///
/// Counterpart of Nalix.SDK.Transport.TransportSession.
#[derive(Clone)]
pub struct Session {
    pub(super) core: Arc<Core>,
    cancel: Option<CancelToken>,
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
        Self { core, cancel: None }
    }

    /// The same session for calls that `token` may cancel: requests with their retries, streams, channels, waiting for a
    /// packet, connecting and the rest that waits. It takes the place of an earlier token.
    ///
    /// ```no_run
    /// # fn example(session: &nalix::Session, query: nalix::Packet) -> nalix::Result<()> {
    /// let token = nalix::CancelToken::new();
    /// let stop = token.clone(); // stop.cancel() on another thread ends the request
    /// let reply: nalix::Packet = session.with_cancel(&token).request(&query)?;
    /// # Ok(())
    /// # }
    /// ```
    #[must_use = "the token applies to the session this returns"]
    pub fn with_cancel(&self, token: &CancelToken) -> Self {
        Self { core: self.core.clone(), cancel: Some(token.clone()) }
    }

    fn caller(&self) -> Caller<'_> {
        Caller::new(&self.core, self.cancel.as_ref())
    }

    // ---- Connection ----

    /// Opens the transport only. Most callers want [`connect_with_resume`](Self::connect_with_resume): hosts close
    /// connections that do not authenticate in time.
    pub fn connect(&self) -> Result<()> {
        self.caller().connect(None)
    }

    /// Connects and authenticates: resumes the session when there is one, otherwise runs the handshake. Does nothing when
    /// the session is authenticated already.
    ///
    /// Requests of other threads wait meanwhile. When several threads call it, one authenticates, and to the others the
    /// session counts as resumed. After it failed or was cancelled, requests fail until the session is authenticated: call
    /// it again, or [`disconnect`](Self::disconnect) to give up.
    pub fn connect_with_resume(&self) -> Result<ConnectOutcome> {
        resume::connect_with_resume(self.caller(), None)
    }

    pub fn handshake(&self) -> Result<HandshakeResult> {
        handshake::handshake(self.caller())
    }

    /// Resumes on an open connection. NONE means resumed; anything else says why not.
    pub fn resume(&self) -> Result<ProtocolReason> {
        resume::resume(self.caller())
    }

    /// Waits for a running auto-reconnect or [`connect_with_resume`](Self::connect_with_resume), then reports whether
    /// requests can be sent.
    pub fn wait_until_ready(&self, timeout: Option<Duration>) -> Result<()> {
        self.caller().wait_until_ready(timeout)
    }

    /// Closes the connection in an orderly way, within 2 seconds, and stops auto-reconnect. Pending requests and a running
    /// connect fail with CANCELLED. The session can connect and resume again.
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

    /// Trusts a DER certificate for `wss://` from the next connection on.
    pub(crate) fn add_root_certificate(&self, certificate: Vec<u8>) -> Result<()> {
        websocket_transport::check_certificate(&certificate)?;
        self.core.root_certificates.lock().unwrap_or_else(|e| e.into_inner()).push(certificate);
        Ok(())
    }

    // ---- Packets: types generated by NxProto, or raw packets where a type is asked for as `Packet` ----

    /// Queues a packet and returns its sequence id. It is compressed and encrypted as the session is set up.
    pub fn send(&self, message: &impl ToPacket) -> Result<u16> {
        self.transmit(message, None)
    }

    /// [`send`](Self::send) with a say in whether the packet is encrypted.
    pub fn send_with(&self, message: &impl ToPacket, encrypt: bool) -> Result<u16> {
        self.transmit(message, Some(encrypt))
    }

    pub(crate) fn transmit(&self, message: &impl ToPacket, encrypt: Option<bool>) -> Result<u16> {
        let packet = self.core.stamp(message.to_packet()?);
        self.caller().transmit(&packet, encrypt)?;
        Ok(packet.header.sequence_id)
    }

    /// Sends a SYSTEM_CONTROL frame, unencrypted as the protocol wants it.
    pub fn send_control(&self, control_type: ControlType, reason: ProtocolReason) -> Result<u16> {
        self.send_with(&ControlMessage::new(control_type, reason).to_packet(), false)
    }

    /// Sends a packet and waits for the reply of type `R` with the same sequence id:
    /// `let reply: LoginReply = session.request(&login)?`.
    pub fn request<R: FromPacket>(&self, message: &impl ToPacket) -> Result<R> {
        self.request_with(message, &RequestOptions::default())
    }

    /// [`request`](Self::request) with a timeout, retries or a deadline of its own.
    pub fn request_with<R: FromPacket>(&self, message: &impl ToPacket, options: &RequestOptions) -> Result<R> {
        self.request_reply(message, R::ACCEPTED_OPCODE, options).and_then(R::from_packet)
    }

    /// [`request_with`](Self::request_with) for a raw reply with this opcode.
    pub fn request_opcode(&self, message: &impl ToPacket, opcode: u16, options: &RequestOptions) -> Result<Packet> {
        self.request_reply(message, Some(opcode), options)
    }

    fn request_reply(&self, message: &impl ToPacket, opcode: Option<u16>, options: &RequestOptions) -> Result<Packet> {
        let packet = self.core.stamp(message.to_packet()?);
        let sequence_id = packet.header.sequence_id;
        let matches = opcode.map(|opcode| {
            Arc::new(move |p: &Packet| p.header.sequence_id == sequence_id && p.opcode() == opcode) as Matcher
        });
        request::request(self.caller(), packet, options, matches)
    }

    /// Sends a packet and waits for the first `R` that `matches` accepts, for replies that do not echo the sequence id.
    /// `matches` runs while packets are being received: keep it short, and use neither the session nor a token in it.
    pub fn request_matching<R: FromPacket>(
        &self,
        message: &impl ToPacket,
        options: &RequestOptions,
        matches: impl Fn(&R) -> bool + Send + Sync + 'static,
    ) -> Result<R> {
        let matches = Arc::new(move |p: &Packet| accepts(p, &matches));
        request::request(self.caller(), message.to_packet()?, options, Some(matches)).and_then(R::from_packet)
    }

    /// Sends a request that many packets of type `T` answer. The stream ends after the one marked as the last.
    pub fn stream<T: StreamMessage>(&self, message: &impl ToPacket) -> Result<PacketStream<T>> {
        self.stream_with(message, &StreamOptions::default())
    }

    /// [`stream`](Self::stream) with a limit for how long the server may be quiet.
    pub fn stream_with<T: StreamMessage>(
        &self,
        message: &impl ToPacket,
        options: &StreamOptions,
    ) -> Result<PacketStream<T>> {
        self.stream_until(message, options, T::is_end_of_stream)
    }

    /// [`stream_with`](Self::stream_with) for packets without a mark: `is_end` tells the last one, which is delivered too.
    pub fn stream_until<T: FromPacket>(
        &self,
        message: &impl ToPacket,
        options: &StreamOptions,
        is_end: impl Fn(&T) -> bool + Send + 'static,
    ) -> Result<PacketStream<T>> {
        stream::stream(self.caller(), message.to_packet()?, options, StreamShape::until(is_end))
    }

    /// [`stream_until`](Self::stream_until) for raw packets, of one opcode or of any.
    pub fn stream_opcode(
        &self,
        message: &impl ToPacket,
        opcode: Option<u16>,
        options: &StreamOptions,
        is_end: impl Fn(&Packet) -> bool + Send + 'static,
    ) -> Result<PacketStream> {
        stream::stream(self.caller(), message.to_packet()?, options, StreamShape::raw(opcode, is_end))
    }

    /// Receives a whole [`stream`](Self::stream) and asks again once when it did not complete within 9 seconds. For
    /// requests that may be repeated. A packet that only [terminates](StreamMessage::is_terminator) the stream is left out.
    pub fn collect<T: StreamMessage>(&self, message: &impl ToPacket) -> Result<Vec<T>> {
        self.collect_with(message, &CollectOptions::default())
    }

    /// [`collect`](Self::collect) with a timeout and a number of attempts of its own.
    pub fn collect_with<T: StreamMessage>(&self, message: &impl ToPacket, options: &CollectOptions) -> Result<Vec<T>> {
        let mut items = self.collect_until(message, options, T::is_end_of_stream)?;
        drop_terminator(&mut items);
        Ok(items)
    }

    /// [`collect_with`](Self::collect_with) for packets without a mark: `is_end` tells the last one.
    pub fn collect_until<T: FromPacket>(
        &self,
        message: &impl ToPacket,
        options: &CollectOptions,
        is_end: impl Fn(&T) -> bool + Send + Sync + 'static,
    ) -> Result<Vec<T>> {
        let is_end = Arc::new(is_end);
        stream::collect(self.caller(), message.to_packet()?, options, || {
            let is_end = is_end.clone();
            StreamShape::until(move |item: &T| is_end(item))
        })
    }

    /// [`collect_until`](Self::collect_until) for raw packets, of one opcode or of any.
    pub fn collect_opcode(
        &self,
        message: &impl ToPacket,
        opcode: Option<u16>,
        options: &CollectOptions,
        is_end: impl Fn(&Packet) -> bool + Send + Sync + 'static,
    ) -> Result<Vec<Packet>> {
        let is_end = Arc::new(is_end);
        stream::collect(self.caller(), message.to_packet()?, options, || {
            let is_end = is_end.clone();
            StreamShape::raw(opcode, move |packet| is_end(packet))
        })
    }

    /// Sends a request that is answered by a header `H` and a stream of `T`. Each gets `timeout` of its own.
    pub fn request_with_stream<H: FromPacket, T: StreamMessage>(
        &self,
        message: &impl ToPacket,
        timeout: Duration,
    ) -> Result<(H, Vec<T>)> {
        let (Some(header_opcode), Some(opcode)) = (H::ACCEPTED_OPCODE, T::ACCEPTED_OPCODE) else {
            let text = "The header and the items need types with an opcode";
            return Err(NalixError::new(StatusCode::InvalidArgument, text));
        };
        // An undecodable item ends the stream; decoding it again below reports why.
        let is_end = |p: &Packet| T::from_packet(p.clone()).map_or(true, |m| m.is_end_of_stream());
        let parts = [StreamPart { opcode, is_end: &is_end }];
        let (header, items) = self.request_with_streams(message, header_opcode, &parts, timeout)?;
        let header = H::from_packet(header)?;
        let mut items = items.into_iter().flatten().map(T::from_packet).collect::<Result<_>>()?;
        drop_terminator(&mut items);
        Ok((header, items))
    }

    /// Sends a request that is answered by a header packet and one stream per entry of `parts`. The header and every
    /// stream get `timeout` of their own.
    pub fn request_with_streams(
        &self,
        message: &impl ToPacket,
        header_opcode: u16,
        parts: &[StreamPart<'_>],
        timeout: Duration,
    ) -> Result<(Packet, Vec<Vec<Packet>>)> {
        stream::request_with_streams(self.caller(), message.to_packet()?, header_opcode, parts, timeout)
    }

    /// Waits for a `T` that answers no request. One that arrives before the call is missed; use a
    /// [`channel`](Self::channel) opened beforehand if that can happen. `matches` runs while packets are being received:
    /// keep it short, and use neither the session nor a token in it.
    pub fn wait_for<T: FromPacket>(
        &self,
        matches: impl Fn(&T) -> bool + Send + 'static,
        timeout: Duration,
    ) -> Result<T> {
        channel::wait_for(self.caller(), move |p| accepts(p, &matches), timeout).and_then(T::from_packet)
    }

    /// Queues packets of type `T` that answer no request, for reading on a thread of your choice. When `capacity`
    /// packets are waiting the oldest is dropped; None sets no limit.
    pub fn channel<T: FromPacket>(&self, capacity: Option<usize>) -> PacketChannel<T> {
        channel::channel(self.caller(), T::ACCEPTED_OPCODE, capacity)
    }

    /// A [`channel`](Self::channel) of raw packets with this opcode.
    pub fn channel_opcode(&self, opcode: u16, capacity: Option<usize>) -> PacketChannel {
        channel::channel(self.caller(), Some(opcode), capacity)
    }

    // ---- Protocol ----

    pub fn ping(&self, timeout: Duration) -> Result<Duration> {
        time_sync::ping(self.caller(), timeout)
    }

    pub fn sync_time(&self, timeout: Duration) -> Result<TimeSyncResult> {
        time_sync::sync_time(self.caller(), timeout)
    }

    /// Moves to a new session key. What other threads send waits until the server has done the same. The new key stays when
    /// the call is cancelled or gets no answer in time.
    pub fn rekey(&self, timeout: Duration) -> Result<()> {
        key_rotation::rekey(self.caller(), timeout)
    }

    /// Switches between ChaCha20-Poly1305 and Salsa20-Poly1305, in the way of [`rekey`](Self::rekey).
    pub fn update_cipher(&self, suite: CipherSuiteType, timeout: Duration) -> Result<()> {
        key_rotation::update_cipher(self.caller(), suite, timeout)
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

    /// Packets of type `T` that answer no request: `session.on(|chat: &ChatMessage| ...)`. One that cannot be decoded
    /// goes to [`on_error`](Self::on_error).
    pub fn on<T: FromPacket>(&self, callback: impl Fn(&T) + Send + Sync + 'static) -> Subscription {
        let core = Arc::downgrade(&self.core);
        self.on_packet(move |packet| {
            if T::ACCEPTED_OPCODE.is_some_and(|opcode| opcode != packet.opcode()) {
                return;
            }
            match T::from_packet(packet.clone()) {
                Ok(message) => callback(&message),
                Err(error) => {
                    if let Some(core) = core.upgrade() {
                        core.events.emit(Event::Error(error));
                    }
                }
            }
        })
    }

    /// The next packet of type `T` that answers no request.
    pub fn once<T: FromPacket>(&self, callback: impl FnOnce(&T) + Send + 'static) -> Subscription {
        self.on(only_once(callback))
    }

    /// Raw packets with this opcode that answer no request.
    pub fn on_opcode(&self, opcode: u16, callback: impl Fn(&Packet) + Send + Sync + 'static) -> Subscription {
        self.on_packet(move |packet| {
            if packet.opcode() == opcode {
                callback(packet);
            }
        })
    }

    /// The next raw packet with this opcode that answers no request.
    pub fn once_opcode(&self, opcode: u16, callback: impl FnOnce(&Packet) + Send + 'static) -> Subscription {
        self.on_opcode(opcode, only_once(callback))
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

fn accepts<T: FromPacket>(packet: &Packet, matches: impl Fn(&T) -> bool) -> bool {
    T::ACCEPTED_OPCODE.is_none_or(|opcode| opcode == packet.opcode())
        && T::from_packet(packet.clone()).is_ok_and(|message| matches(&message))
}

fn drop_terminator<T: StreamMessage>(items: &mut Vec<T>) {
    if items.last().is_some_and(|last| last.is_end_of_stream() && last.is_terminator()) {
        items.pop();
    }
}

fn only_once<T>(callback: impl FnOnce(&T) + Send + 'static) -> impl Fn(&T) + Send + Sync + 'static {
    let callback = Mutex::new(Some(callback));
    move |value| {
        let callback = callback.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(callback) = callback {
            callback(value);
        }
    }
}
