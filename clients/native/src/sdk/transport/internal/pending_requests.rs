use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use crate::abstractions::networking::packets::Packet;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::codec::protocol_frames::Directive;
use crate::sdk::transport::internal::packet_routes::call_filter;

/// Decides whether a packet answers a request, in place of the match by sequence id.
pub type Predicate = Box<dyn Fn(&Packet) -> bool + Send>;

struct Waiter {
    id: u64,
    sequence_id: u16,
    opcode: u16,
    predicate: Option<Predicate>,
    reply: SyncSender<Result<Packet>>,
}

impl Waiter {
    fn is_answered_by(&self, packet: &Packet) -> bool {
        match &self.predicate {
            Some(predicate) => call_filter(predicate, packet),
            // A directive with this sequence id is a verdict on the request, not its reply.
            None => {
                self.sequence_id == packet.header.sequence_id
                    && (!Directive::is_directive(packet) || self.opcode == packet.opcode())
            }
        }
    }
}

#[derive(Default)]
struct Table {
    next_id: u64,
    waiters: Vec<Waiter>,
}

/// Requests waiting for their reply. Counterpart of Nalix.SDK.Transport.Internal.PendingRequestTable.
#[derive(Default)]
pub struct PendingRequests {
    table: Mutex<Table>,
}

impl PendingRequests {
    pub fn register(&self, sequence_id: u16, opcode: u16, predicate: Option<Predicate>) -> PendingReply<'_> {
        let (reply, receiver) = sync_channel(1);
        let mut table = self.lock();
        table.next_id += 1;
        let id = table.next_id;
        table.waiters.push(Waiter { id, sequence_id, opcode, predicate, reply });
        PendingReply { requests: self, id, receiver }
    }

    /// Completes the request `packet` answers. Gives the packet back when there is none.
    pub fn resolve(&self, packet: Packet) -> std::result::Result<(), Packet> {
        match self.take(|w| w.is_answered_by(&packet)) {
            Some(waiter) => {
                let _ = waiter.reply.send(Ok(packet));
                Ok(())
            }
            None => Err(packet),
        }
    }

    /// Fails the request with this sequence id if `matches` accepts its opcode.
    pub fn fail(&self, sequence_id: u16, matches: impl Fn(u16) -> bool, error: NalixError) -> bool {
        match self.take(|w| sequence_id != 0 && w.sequence_id == sequence_id && matches(w.opcode)) {
            Some(waiter) => waiter.reply.send(Err(error)).is_ok(),
            None => false,
        }
    }

    pub fn fail_all(&self, error: &NalixError) {
        for waiter in std::mem::take(&mut self.lock().waiters) {
            let _ = waiter.reply.send(Err(error.clone()));
        }
    }

    fn take(&self, matches: impl Fn(&Waiter) -> bool) -> Option<Waiter> {
        let mut table = self.lock();
        let index = table.waiters.iter().position(matches)?;
        Some(table.waiters.remove(index))
    }

    fn lock(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The reply of one registered request. Dropping it withdraws the request.
pub struct PendingReply<'a> {
    requests: &'a PendingRequests,
    id: u64,
    receiver: Receiver<Result<Packet>>,
}

impl PendingReply<'_> {
    pub fn wait(self, timeout: Duration) -> Result<Packet> {
        match self.receiver.recv_timeout(timeout) {
            Ok(result) => result,
            Err(RecvTimeoutError::Timeout) => Err(NalixError::new(
                StatusCode::DeadlineExceeded,
                format!("No reply within {} ms", timeout.as_millis()),
            )),
            Err(RecvTimeoutError::Disconnected) => Err(NalixError::new(StatusCode::Internal, "Request was dropped")),
        }
    }
}

impl Drop for PendingReply<'_> {
    fn drop(&mut self) {
        self.requests.take(|w| w.id == self.id);
    }
}
