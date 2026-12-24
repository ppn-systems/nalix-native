use std::sync::Arc;

use crate::abstractions::networking::packets::Packet;
use crate::abstractions::status::Result;
use crate::sdk::options::{RequestBudget, RequestOptions};
use crate::sdk::transport::internal::core::{disconnected, Core, Exchange};
use crate::sdk::transport::internal::pending_requests::Predicate;
use crate::sdk::transport::internal::reconnect::jitter;

/// Decides whether a packet answers the request, in place of the match by sequence id.
pub type Matcher = Arc<dyn Fn(&Packet) -> bool + Send + Sync>;

/// Sends a request and waits for its reply, retrying as `options` allow. All attempts share one sequence id, so a late
/// reply to an earlier one still completes the request. Matches RequestExtensions.RequestAsync.
pub fn request(core: &Core, packet: Packet, options: &RequestOptions, matches: Option<Matcher>) -> Result<Packet> {
    let budget = RequestBudget::new(options, core.options.request_timeout);
    let epoch = core.epoch();
    core.wait_until_ready(Some(budget.attempt_timeout()))?;

    let packet = core.stamp(packet);
    let mut retry = 1;
    loop {
        let predicate = matches.clone().map(|m| Box::new(move |p: &Packet| m(p)) as Predicate);
        let exchange = Exchange { encrypt: options.encrypt, predicate, ..Exchange::new(budget.attempt_timeout()) };
        let error = match core.exchange(&packet, exchange) {
            Ok(reply) => return Ok(reply),
            Err(error) => error,
        };
        match budget.retry_delay(retry, &error, jitter()) {
            Some(delay) if core.signal().sleep_while_epoch(epoch, delay) => {}
            Some(_) => return Err(disconnected()),
            None => return Err(error),
        }
        retry += 1;
    }
}
