use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Weak};

use super::core::Core;
use super::spawn;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::environment::random::secure_random;
use crate::sdk::options::backoff;
use crate::sdk::transport::extensions::resume;
use crate::sdk::transport::Session;

/// A number in -0.2..=0.2 that spreads waits, so that clients do not return in lockstep.
pub fn jitter() -> f64 {
    secure_random::<4>().map_or(0.0, |b| f64::from(u32::from_le_bytes(b)) / f64::from(u32::MAX) * 0.4 - 0.2)
}

/// Restores a lost connection on a thread of its own: reopen, authenticate again, run the hook, and only then report
/// the session as ready. Counterpart of Nalix.SDK.Transport.Internal.ReconnectSupervisor.
pub fn start(core: &Arc<Core>, epoch: u64) {
    let weak = Arc::downgrade(core);
    if let Err(error) = spawn("nalix-reconnect", move || run(weak, epoch)) {
        core.give_up_recovery(epoch, error);
    }
}

fn run(weak: Weak<Core>, epoch: u64) {
    let Some(signal) = weak.upgrade().map(|core| {
        core.enter_recovery_thread(epoch);
        core.signal()
    }) else {
        return;
    };

    for attempt in 1u32.. {
        let Some((delay, limit)) = weak.upgrade().map(|core| {
            let o = &core.options;
            (backoff(o.reconnect_interval, o.max_reconnect_delay, attempt, jitter()), o.max_reconnect_attempts)
        }) else {
            return;
        };
        if limit > 0 && attempt > limit {
            if let Some(core) = weak.upgrade() {
                let error =
                    NalixError::new(StatusCode::Unavailable, format!("Gave up reconnecting after {limit} attempt(s)"));
                core.give_up_recovery(epoch, error);
            }
            return;
        }
        // Holds no reference while sleeping, so an abandoned session can go away.
        if !signal.sleep_while_epoch(epoch, delay, None) {
            return;
        }
        let Some(core) = weak.upgrade() else { return };
        let recovered = attempt_once(&core, epoch);
        if core.epoch() != epoch {
            return;
        }
        match recovered {
            Ok(()) if core.finish_recovery(epoch) => return,
            Ok(()) => {} // dropped again meanwhile
            Err(error) => core.drop_link(epoch, &error),
        }
    }
}

fn attempt_once(core: &Arc<Core>, epoch: u64) -> Result<()> {
    if !core.requires_authentication() {
        return core.connect(Some(epoch), None);
    }
    let outcome = resume::connect_with_resume((&**core).into(), Some(epoch))?;
    let hook = if outcome.resumed { &core.options.on_resumed } else { &core.options.on_reauthenticate };
    let Some(hook) = hook else { return Ok(()) };
    catch_unwind(AssertUnwindSafe(|| hook(&Session::from_core(core.clone()))))
        .unwrap_or_else(|_| Err(NalixError::new(StatusCode::Internal, "The reconnect hook panicked")))
}
