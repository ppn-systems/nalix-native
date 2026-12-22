use std::sync::Arc;
use std::time::Duration;

use super::extensions::channel::{self, PacketChannel};
use super::extensions::request;
use super::extensions::stream::{self, PacketStream, StreamPart, StreamShape};
use super::internal::event_dispatcher::{Event, Subscription};
use super::Session;
use crate::abstractions::networking::message::{PacketMessage, StreamMessage};
use crate::abstractions::networking::packets::Packet;
use crate::abstractions::status::Result;
use crate::sdk::options::{CollectOptions, RequestOptions, StreamOptions};

fn decode<T: PacketMessage>(packet: Packet) -> Result<T> {
    T::from_packet(&packet)
}

fn shape<T: StreamMessage>() -> StreamShape<T> {
    StreamShape { opcode: Some(T::OPCODE), decode: decode::<T>, is_end: Box::new(T::is_end_of_stream) }
}

/// The same operations with message types in place of raw packets, for example
/// `let reply: LoginReply = session.request_message(&login, &options)?`.
impl Session {
    pub fn send_message(&self, message: &impl PacketMessage) -> Result<u16> {
        self.send(&message.to_packet()?)
    }

    /// Waits for the reply of type `R` with the same sequence id.
    pub fn request_message<R: PacketMessage>(
        &self,
        message: &impl PacketMessage,
        options: &RequestOptions,
    ) -> Result<R> {
        let packet = self.core.stamp(&message.to_packet()?);
        let sequence_id = packet.header.sequence_id;
        let matches = Arc::new(move |p: &Packet| p.header.sequence_id == sequence_id && p.opcode() == R::OPCODE);
        request::request(&self.core, &packet, options, Some(matches)).and_then(decode)
    }

    /// Messages of type `T` that answer no request. One that cannot be decoded goes to
    /// [`on_error`](Self::on_error).
    pub fn on_message<T: PacketMessage>(&self, callback: impl Fn(&T) + Send + Sync + 'static) -> Subscription {
        let core = Arc::downgrade(&self.core);
        self.on(T::OPCODE, move |packet| match T::from_packet(packet) {
            Ok(message) => callback(&message),
            Err(error) => {
                if let Some(core) = core.upgrade() {
                    core.events.emit(Event::Error(error));
                }
            }
        })
    }

    /// Waits for a message that answers no request.
    pub fn wait_for_message<T: PacketMessage>(
        &self,
        matches: impl Fn(&T) -> bool + Send + 'static,
        timeout: Duration,
    ) -> Result<T> {
        let accepts = move |p: &Packet| p.opcode() == T::OPCODE && T::from_packet(p).is_ok_and(|m| matches(&m));
        channel::wait_for(&self.core, accepts, timeout).and_then(decode)
    }

    /// A [`channel`](Self::channel) of messages.
    pub fn message_channel<T: PacketMessage>(&self, capacity: Option<usize>) -> PacketChannel<T> {
        channel::channel(&self.core, T::OPCODE, capacity, decode::<T>)
    }

    /// A [`stream`](Self::stream) that ends by itself after the message marked as the last.
    pub fn stream_messages<T: StreamMessage>(
        &self,
        message: &impl PacketMessage,
        options: &StreamOptions,
    ) -> Result<PacketStream<T>> {
        stream::stream(&self.core, &message.to_packet()?, options, shape())
    }

    /// Receives a whole stream, see [`collect_stream`](Self::collect_stream).
    pub fn collect_messages<T: StreamMessage>(
        &self,
        message: &impl PacketMessage,
        options: &CollectOptions,
    ) -> Result<Vec<T>> {
        stream::collect(&self.core, &message.to_packet()?, options, shape)
    }

    /// Sends a request that is answered by a header `H` and a stream of `T`. For more streams see
    /// [`request_with_streams`](Self::request_with_streams).
    pub fn request_with_stream<H: PacketMessage, T: StreamMessage>(
        &self,
        message: &impl PacketMessage,
        timeout: Duration,
    ) -> Result<(H, Vec<T>)> {
        // An undecodable item ends the stream; decoding it again below reports why.
        let is_end = |p: &Packet| T::from_packet(p).map_or(true, |m| m.is_end_of_stream());
        let parts = [StreamPart { opcode: T::OPCODE, is_end: &is_end }];
        let (header, items) = self.request_with_streams(&message.to_packet()?, H::OPCODE, &parts, timeout)?;
        Ok((decode(header)?, items.into_iter().flatten().map(decode).collect::<Result<_>>()?))
    }
}
