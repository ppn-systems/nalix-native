use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;

use crate::abstractions::networking::packets::Packet;
use crate::abstractions::status::{NalixError, Result, StatusCode};

/// Calls a filter of the user's. It runs on the thread that reads the connection, which must outlive a panic in it; that
/// packet then counts as not matching.
pub fn call_filter(filter: &dyn Fn(&Packet) -> bool, packet: &Packet) -> bool {
    catch_unwind(AssertUnwindSafe(|| filter(packet))).unwrap_or(false)
}

type Filter = Box<dyn Fn(&Packet) -> bool + Send>;

#[derive(Default)]
struct Queue {
    packets: VecDeque<Packet>,
    /// Why nothing more will arrive.
    ended: Option<NalixError>,
}

/// Packets waiting for the thread that reads them.
struct Inbox {
    queue: Mutex<Queue>,
    changed: Condvar,
    capacity: usize,
}

impl Inbox {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn push(&self, packet: Packet) {
        let mut queue = self.lock();
        if queue.packets.len() == self.capacity {
            queue.packets.pop_front();
        }
        queue.packets.push_back(packet);
        self.changed.notify_all();
    }

    fn end(&self, error: NalixError) {
        self.lock().ended.get_or_insert(error);
        self.changed.notify_all();
    }
}

/// The request whose replies a route takes for itself.
struct Request {
    sequence_id: u16,
    opcode: u16,
}

struct Entry {
    id: u64,
    accepts: Filter,
    request: Option<Request>,
    inbox: Arc<Inbox>,
}

#[derive(Default)]
struct Table {
    next_id: u64,
    entries: Vec<Entry>,
}

/// Hands packets that answer no single-reply request to the threads that wait for them: streams, channels and
/// `wait_for`.
#[derive(Default)]
pub struct PacketRoutes {
    table: Mutex<Table>,
}

impl PacketRoutes {
    /// Copies every accepted packet to the route. When `capacity` packets are waiting the oldest is dropped.
    pub fn watch(
        self: &Arc<Self>,
        capacity: Option<usize>,
        accepts: impl Fn(&Packet) -> bool + Send + 'static,
    ) -> Route {
        self.add(capacity, None, Box::new(accepts))
    }

    /// Takes the accepted replies to `request`; nobody else sees them.
    pub fn claim(self: &Arc<Self>, request: &Packet, accepts: impl Fn(&Packet) -> bool + Send + 'static) -> Route {
        let sequence_id = request.header.sequence_id;
        let accepts = move |p: &Packet| p.header.sequence_id == sequence_id && accepts(p);
        self.add(None, Some(Request { sequence_id, opcode: request.opcode() }), Box::new(accepts))
    }

    fn add(self: &Arc<Self>, capacity: Option<usize>, request: Option<Request>, accepts: Filter) -> Route {
        let capacity = capacity.map_or(usize::MAX, |c| c.max(1));
        let inbox = Arc::new(Inbox { queue: Mutex::default(), changed: Condvar::new(), capacity });
        let mut table = self.lock();
        table.next_id += 1;
        let id = table.next_id;
        table.entries.push(Entry { id, accepts, request, inbox: inbox.clone() });
        Route { routes: self.clone(), id, inbox }
    }

    /// Delivers a packet. Gives it back unless a route claimed it.
    pub fn deliver(&self, packet: Packet) -> Option<Packet> {
        let table = self.lock();
        if let Some(entry) = table.entries.iter().find(|e| e.request.is_some() && (e.accepts)(&packet)) {
            entry.inbox.push(packet);
            return None;
        }
        for entry in table.entries.iter().filter(|e| e.request.is_none() && (e.accepts)(&packet)) {
            entry.inbox.push(packet.clone());
        }
        Some(packet)
    }

    /// Ends the route that claims the replies to this request if `matches` accepts the request's opcode.
    pub fn fail(&self, sequence_id: u16, matches: impl Fn(u16) -> bool, error: &NalixError) -> bool {
        let mut table = self.lock();
        let concerned = |e: &Entry| {
            e.request.as_ref().is_some_and(|r| sequence_id != 0 && r.sequence_id == sequence_id && matches(r.opcode))
        };
        match table.entries.iter().position(concerned) {
            Some(index) => {
                table.entries.remove(index).inbox.end(error.clone());
                true
            }
            None => false,
        }
    }

    pub fn fail_all(&self, error: &NalixError) {
        for entry in std::mem::take(&mut self.lock().entries) {
            entry.inbox.end(error.clone());
        }
    }

    fn lock(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The receiving end of a route; dropping it removes the route.
pub struct Route {
    routes: Arc<PacketRoutes>,
    id: u64,
    inbox: Arc<Inbox>,
}

impl Route {
    /// The next packet. Fails with DEADLINE_EXCEEDED at `deadline`, or with the reason once the route has ended and
    /// everything that arrived before was read.
    pub fn receive(&self, deadline: Option<Instant>) -> Result<Packet> {
        let mut queue = self.inbox.lock();
        loop {
            if let Some(packet) = next(&mut queue)? {
                return Ok(packet);
            }
            queue = match deadline {
                None => self.inbox.changed.wait(queue).unwrap_or_else(|e| e.into_inner()),
                Some(deadline) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(NalixError::new(StatusCode::DeadlineExceeded, "No packet arrived in time"));
                    }
                    self.inbox.changed.wait_timeout(queue, left).unwrap_or_else(|e| e.into_inner()).0
                }
            };
        }
    }

    /// A packet that has already arrived.
    pub fn try_receive(&self) -> Result<Option<Packet>> {
        next(&mut self.inbox.lock())
    }
}

fn next(queue: &mut Queue) -> Result<Option<Packet>> {
    match (queue.packets.pop_front(), &queue.ended) {
        (None, Some(error)) => Err(error.clone()),
        (packet, _) => Ok(packet),
    }
}

impl Drop for Route {
    fn drop(&mut self) {
        self.routes.lock().entries.retain(|e| e.id != self.id);
    }
}
