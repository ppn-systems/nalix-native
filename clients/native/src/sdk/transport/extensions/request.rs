use crate::abstractions::networking::packets::Packet;
use crate::abstractions::status::Result;
use crate::sdk::options::{RequestBudget, RequestOptions};
use crate::sdk::transport::internal::core::{Core, Exchange};
use crate::sdk::transport::internal::reconnect::jitter;

/// Sends a request and waits for its reply, retrying as `options` allow. All attempts share one sequence id, so a late
/// reply to an earlier one still completes the request. Matches RequestExtensions.RequestAsync.
pub fn request(core: &Core, packet: &Packet, options: &RequestOptions) -> Result<Packet> {
    let budget = RequestBudget::new(options, core.options.request_timeout);
    core.wait_until_ready(Some(budget.attempt_timeout()))?;

    let packet = core.stamp(packet);
    let mut retry = 1;
    loop {
        let exchange = Exchange { encrypt: options.encrypt, ..Exchange::new(budget.attempt_timeout()) };
        let error = match core.exchange(&packet, exchange) {
            Ok(reply) => return Ok(reply),
            Err(error) => error,
        };
        match budget.retry_delay(retry, &error, jitter()) {
            Some(delay) => std::thread::sleep(delay),
            None => return Err(error),
        }
        retry += 1;
    }
}
