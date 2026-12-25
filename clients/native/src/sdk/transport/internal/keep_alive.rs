use std::sync::{Arc, Weak};

use super::core::Core;
use super::spawn;
use crate::abstractions::networking::protocols::ProtocolReason;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::sdk::transport::extensions::time_sync;

/// Pings the server on connection `link` until that connection ends, and drops it after too many missed pongs.
/// Counterpart of Nalix.SDK.Transport.Internal.KeepAliveMonitor.
pub fn start(core: &Arc<Core>, link: u64) -> Result<()> {
    let Some(interval) = core.options.keep_alive_interval else {
        return Ok(());
    };
    let weak: Weak<Core> = Arc::downgrade(core);
    let signal = core.signal();
    spawn("nalix-keepalive", move || {
        let mut misses = 0;
        loop {
            if !signal.sleep_while_linked(link, interval) {
                return;
            }
            let Some(core) = weak.upgrade() else { return };
            if core.is_authenticating() {
                continue;
            }
            match time_sync::keep_alive((&*core).into(), core.options.keep_alive_timeout) {
                Ok(_) => misses = 0,
                Err(_) => misses += 1,
            }
            if misses >= core.options.keep_alive_miss_threshold.max(1) {
                let error =
                    NalixError::new(StatusCode::Unavailable, format!("Keep-alive failed: {misses} missed pong(s)"));
                core.on_lost(link, error.with_reason(ProtocolReason::KEEPALIVE_FAILED));
                return;
            }
        }
    })?;
    Ok(())
}
