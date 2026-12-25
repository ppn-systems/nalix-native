use std::time::{Duration, Instant};

use crate::abstractions::networking::message::FromPacket;
use crate::abstractions::networking::packets::Packet;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::sdk::options::{CollectOptions, StreamOptions};
use crate::sdk::transport::cancel_token::Cancellation;
use crate::sdk::transport::internal::caller::Caller;
use crate::sdk::transport::internal::packet_routes::{no_packet, CancelHandle, Route};

/// Tells the last packet of a stream.
type EndTest<T> = Box<dyn Fn(&T) -> bool + Send>;

/// The packets that answer one request, as an iterator. It ends after the last packet, or after the first error.
/// Dropping it early is fine. Counterpart of StreamExtensions.StreamAsync.
#[must_use = "a stream does nothing unless it is read"]
pub struct PacketStream<T = Packet> {
    route: Route,
    _cancellation: Option<Cancellation>,
    is_end: EndTest<T>,
    inactivity_timeout: Option<Duration>,
    done: bool,
}

impl<T: FromPacket> PacketStream<T> {
    fn read(&mut self, deadline: Option<Instant>) -> Result<Option<T>> {
        if self.done {
            return Ok(None);
        }
        let quiet = self.inactivity_timeout.and_then(|t| Instant::now().checked_add(t));
        let received = self.route.receive(deadline.into_iter().chain(quiet).min());
        self.accept(received)
    }

    /// The next item, or None after the last one. Unlike the iterator it does not end the stream when nothing arrives
    /// within `timeout`, which is DEADLINE_EXCEEDED: it can be read again.
    pub fn next_timeout(&mut self, timeout: Duration) -> Result<Option<T>> {
        if self.done {
            return Ok(None);
        }
        match self.route.poll(Instant::now().checked_add(timeout)) {
            Ok(None) => Err(no_packet()),
            received => self.accept(received.and_then(|packet| packet.ok_or_else(no_packet))),
        }
    }

    fn accept(&mut self, received: Result<Packet>) -> Result<Option<T>> {
        let result = received.and_then(T::from_packet);
        self.done = match &result {
            Ok(item) => (self.is_end)(item),
            Err(_) => true,
        };
        result.map(Some)
    }
}

impl<T> PacketStream<T> {
    /// Ends the stream from another thread.
    pub fn cancel_handle(&self) -> CancelHandle {
        self.route.cancel_handle()
    }

    pub(crate) fn into_route(self) -> Route {
        self.route
    }
}

impl<T: FromPacket> Iterator for PacketStream<T> {
    type Item = Result<T>;

    fn next(&mut self) -> Option<Result<T>> {
        self.read(None).transpose()
    }
}

/// How the packets of a stream are recognized.
pub struct StreamShape<T> {
    /// Replies with another opcode are left to other listeners.
    opcode: Option<u16>,
    is_end: EndTest<T>,
}

impl<T: FromPacket> StreamShape<T> {
    pub fn until(is_end: impl Fn(&T) -> bool + Send + 'static) -> Self {
        Self { opcode: T::ACCEPTED_OPCODE, is_end: Box::new(is_end) }
    }
}

impl StreamShape<Packet> {
    pub fn raw(opcode: Option<u16>, is_end: impl Fn(&Packet) -> bool + Send + 'static) -> Self {
        Self { opcode, is_end: Box::new(is_end) }
    }
}

pub fn stream<T>(
    caller: Caller,
    request: Packet,
    options: &StreamOptions,
    shape: StreamShape<T>,
) -> Result<PacketStream<T>> {
    caller.wait_until_ready(Some(caller.options.request_timeout))?;
    let request = caller.stamp(request);
    let opcode = shape.opcode;
    let route = caller.routes.claim(&request, move |p| opcode.is_none_or(|o| o == p.opcode()));
    let cancellation = caller.ends(&route);
    caller.transmit(&request, options.encrypt)?;
    Ok(PacketStream {
        route,
        _cancellation: cancellation,
        is_end: shape.is_end,
        inactivity_timeout: options.inactivity_timeout,
        done: false,
    })
}

/// Receives a whole stream, repeating the request when it did not complete in time. Every attempt gets a sequence id of
/// its own, so packets of an abandoned one cannot mix in. Matches StreamExtensions.CollectStreamAsync.
pub fn collect<T: FromPacket>(
    caller: Caller,
    request: Packet,
    options: &CollectOptions,
    shape: impl Fn() -> StreamShape<T>,
) -> Result<Vec<T>> {
    let request = request.with_sequence_id(0);
    let open = StreamOptions { encrypt: options.encrypt, inactivity_timeout: None };
    let mut attempt = 1;
    loop {
        let deadline = options.timeout.and_then(|t| Instant::now().checked_add(t));
        match read_all(stream(caller, request.clone(), &open, shape())?, deadline) {
            Err(e) if is_timeout(&e) && attempt < options.max_attempts => attempt += 1,
            result => return result,
        }
    }
}

fn read_all<T: FromPacket>(mut stream: PacketStream<T>, deadline: Option<Instant>) -> Result<Vec<T>> {
    let mut items = Vec::new();
    while let Some(item) = stream.read(deadline)? {
        items.push(item);
    }
    Ok(items)
}

/// Whether the wait ran out here, as opposed to the server reporting a timeout.
fn is_timeout(error: &NalixError) -> bool {
    error.code == StatusCode::DeadlineExceeded && error.details.advice.is_none()
}

/// One of the streams that follow the header of a composite reply.
pub struct StreamPart<'a> {
    pub opcode: u16,
    /// Tells the last packet of this stream.
    pub is_end: &'a dyn Fn(&Packet) -> bool,
}

/// Sends a request that is answered by one header packet and several streams, in any order. The header and each stream
/// get `timeout` of their own. Matches HeaderStreamExtensions.RequestWithStreamAsync.
pub fn request_with_streams(
    caller: Caller,
    request: Packet,
    header_opcode: u16,
    parts: &[StreamPart<'_>],
    timeout: Duration,
) -> Result<(Packet, Vec<Vec<Packet>>)> {
    let mut opcodes: Vec<u16> = parts.iter().map(|p| p.opcode).collect();
    opcodes.push(header_opcode);
    caller.wait_until_ready(Some(timeout))?;
    let request = caller.stamp(request);
    let route = caller.routes.claim(&request, move |p| opcodes.contains(&p.opcode()));
    let _cancellation = caller.ends(&route);
    caller.transmit(&request, None)?;

    let mut header = None;
    let mut items = vec![Vec::new(); parts.len()];
    let mut ended = vec![false; parts.len()];
    let mut completed = 0;
    let mut deadline = Instant::now().checked_add(timeout);
    loop {
        // What is waited for: the header, then each stream in turn. Its time starts when it is its turn.
        let reached = if header.is_none() { 0 } else { 1 + ended.iter().take_while(|e| **e).count() };
        if reached > parts.len() {
            break;
        }
        if reached > completed {
            completed = reached;
            deadline = Instant::now().checked_add(timeout);
        }
        let packet = route.receive(deadline)?;
        if packet.opcode() == header_opcode {
            header.get_or_insert(packet);
        } else if let Some(i) = parts.iter().position(|p| p.opcode == packet.opcode()) {
            if !ended[i] {
                ended[i] = (parts[i].is_end)(&packet);
                items[i].push(packet);
            }
        }
    }
    Ok((header.unwrap_or_default(), items))
}
