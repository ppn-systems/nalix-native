use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::abstractions::networking::protocols::ControlType;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::codec::protocol_frames::TimeSync;
use crate::sdk::transport::internal::caller::Caller;
use crate::sdk::transport::internal::core::Exchange;

/// Result of [`Session::sync_time`](crate::Session::sync_time).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeSyncResult {
    pub round_trip: Duration,
    /// How far the server clock is ahead of the local one, in milliseconds.
    pub offset_ms: f64,
}

fn exchange(
    caller: Caller,
    kind: ControlType,
    reply: ControlType,
    options: Exchange,
) -> Result<(TimeSync, Duration, f64)> {
    let unix_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
    let message = TimeSync { control_type: kind, unix_ms: unix_ms as i64, mono_ticks: (unix_ms * 1000.0) as i64 };
    let packet = caller.stamp(message.to_packet());
    let sequence_id = packet.header.sequence_id;
    let matches = move |p: &_| TimeSync::is_type(p, reply) && p.header.sequence_id == sequence_id;

    let started = Instant::now();
    let answer = caller.exchange(&packet, Exchange { predicate: Some(Box::new(matches)), ..options })?;
    let round_trip = started.elapsed();
    Ok((TimeSync::from_packet(&answer)?, round_trip, unix_ms))
}

/// Measures the round trip. Matches PingExtensions.PingAsync.
pub fn ping(caller: Caller, timeout: Duration) -> Result<Duration> {
    exchange(caller, ControlType::PING, ControlType::PONG, Exchange::new(timeout)).map(|(_, round_trip, _)| round_trip)
}

/// A ping that also passes while the hooks of a reconnect run.
pub fn keep_alive(caller: Caller, timeout: Duration) -> Result<()> {
    let options = Exchange { keep_alive: true, ..Exchange::new(timeout) };
    exchange(caller, ControlType::PING, ControlType::PONG, options).map(drop)
}

/// Measures round trip and clock offset. Matches TimeSyncExtensions.SyncTimeAsync.
pub fn sync_time(caller: Caller, timeout: Duration) -> Result<TimeSyncResult> {
    let (answer, round_trip, sent_ms) =
        exchange(caller, ControlType::TIMESYNCREQUEST, ControlType::TIMESYNCRESPONSE, Exchange::new(timeout))?;
    if answer.unix_ms <= 0 {
        return Err(NalixError::new(StatusCode::DataLoss, format!("Invalid server time {}", answer.unix_ms)));
    }
    let midpoint = sent_ms + round_trip.as_secs_f64() * 500.0;
    Ok(TimeSyncResult { round_trip, offset_ms: answer.unix_ms as f64 - midpoint })
}
