use std::marker::PhantomData;
use std::time::{Duration, Instant};

use crate::abstractions::networking::message::FromPacket;
use crate::abstractions::networking::packets::Packet;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::sdk::transport::internal::core::Core;
use crate::sdk::transport::internal::packet_routes::{call_filter, CancelHandle, Route};

/// Pushed packets, queued until they are read. Read it from your own thread or game loop where a callback on the
/// session's thread is unhandy. It ends when the connection does; subscribe again after a reconnect.
/// Counterpart of ChannelExtensions.SubscribeChannel.
pub struct PacketChannel<T = Packet> {
    route: Route,
    messages: PhantomData<fn() -> T>,
}

impl<T: FromPacket> PacketChannel<T> {
    /// The next packet. Fails with DEADLINE_EXCEEDED after `timeout`, and with the reason once the connection ended.
    pub fn receive(&self, timeout: Option<Duration>) -> Result<T> {
        self.route.receive(timeout.and_then(|t| Instant::now().checked_add(t))).and_then(T::from_packet)
    }

    /// The next packet if one is waiting. Never blocks.
    pub fn try_receive(&self) -> Result<Option<T>> {
        self.route.try_receive()?.map(T::from_packet).transpose()
    }

    /// Ends the channel from another thread.
    pub fn cancel_handle(&self) -> CancelHandle {
        self.route.cancel_handle()
    }

    pub(crate) fn into_route(self) -> Route {
        self.route
    }
}

pub fn channel<T>(core: &Core, opcode: Option<u16>, capacity: Option<usize>) -> PacketChannel<T> {
    let accepts = move |p: &Packet| opcode.is_none_or(|o| o == p.opcode());
    PacketChannel { route: core.routes.watch(capacity, accepts), messages: PhantomData }
}

/// Waits for a pushed packet. Counterpart of ControlExtensions.AwaitPacketAsync.
pub fn wait_for(core: &Core, matches: impl Fn(&Packet) -> bool + Send + 'static, timeout: Duration) -> Result<Packet> {
    let route = core.routes.watch(None, move |p| call_filter(&matches, p));
    if !core.is_connected() {
        return Err(NalixError::new(StatusCode::Unavailable, "The session is not connected"));
    }
    route.receive(Instant::now().checked_add(timeout))
}
