use std::time::{Duration, Instant};

use crate::abstractions::networking::packets::Packet;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::sdk::transport::internal::core::Core;
use crate::sdk::transport::internal::packet_routes::{call_filter, Route};

/// Turns a received packet into what the caller asked for.
pub(super) type Decoder<T> = fn(Packet) -> Result<T>;

/// Pushed packets, queued until they are read. Read it from your own thread or game loop where a callback on the
/// session's thread is unhandy. It ends when the connection does; subscribe again after a reconnect.
/// Counterpart of ChannelExtensions.SubscribeChannel.
pub struct PacketChannel<T = Packet> {
    route: Route,
    decode: Decoder<T>,
}

impl<T> PacketChannel<T> {
    /// The next packet. Fails with DEADLINE_EXCEEDED after `timeout`, and with the reason once the connection ended.
    pub fn receive(&self, timeout: Option<Duration>) -> Result<T> {
        self.route.receive(timeout.and_then(|t| Instant::now().checked_add(t))).and_then(self.decode)
    }

    /// The next packet if one is waiting. Never blocks.
    pub fn try_receive(&self) -> Result<Option<T>> {
        self.route.try_receive()?.map(self.decode).transpose()
    }
}

pub fn channel<T>(core: &Core, opcode: u16, capacity: Option<usize>, decode: Decoder<T>) -> PacketChannel<T> {
    PacketChannel { route: core.routes.watch(capacity, move |p| p.opcode() == opcode), decode }
}

/// Waits for a pushed packet. Counterpart of ControlExtensions.AwaitPacketAsync.
pub fn wait_for(core: &Core, matches: impl Fn(&Packet) -> bool + Send + 'static, timeout: Duration) -> Result<Packet> {
    let route = core.routes.watch(None, move |p| call_filter(&matches, p));
    if !core.is_connected() {
        return Err(NalixError::new(StatusCode::Unavailable, "The session is not connected"));
    }
    route.receive(Instant::now().checked_add(timeout))
}
