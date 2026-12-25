use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::abstractions::networking::protocols::ProtocolReason;
use crate::abstractions::status::{NalixError, Result, StatusCode};

type Waker = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Wakers {
    next_id: u64,
    entries: Vec<(u64, Waker)>,
}

#[derive(Default)]
struct State {
    cancelled: AtomicBool,
    wakers: Mutex<Wakers>,
}

impl State {
    fn lock(&self) -> MutexGuard<'_, Wakers> {
        self.wakers.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Ends calls from another thread: what waits under this token stops at once with CANCELLED, while the session and its
/// other calls go on. Pass it with [`Session::with_cancel`](crate::Session::with_cancel).
///
/// Clones are the same token. It stays cancelled, so take a new one for the next call. Counterpart of CancellationToken.
#[derive(Clone, Default)]
pub struct CancelToken(Arc<State>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        let wakers = {
            let mut wakers = self.0.lock();
            self.0.cancelled.store(true, Ordering::SeqCst);
            std::mem::take(&mut wakers.entries)
        };
        wakers.into_iter().for_each(|(_, wake)| wake()); // not under the lock: they take others
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::SeqCst)
    }

    /// Calls `wake` when the token is cancelled, now if it is already, unless the result is dropped before.
    pub(crate) fn on_cancel(&self, wake: impl FnOnce() + Send + 'static) -> Cancellation {
        let mut wakers = self.0.lock();
        wakers.next_id += 1;
        let id = wakers.next_id;
        if self.is_cancelled() {
            drop(wakers);
            wake();
        } else {
            wakers.entries.push((id, Box::new(wake)));
        }
        Cancellation { token: self.clone(), id }
    }
}

/// Keeps a wait registered with its token.
#[must_use = "dropping it lets the wait go on when the token is cancelled"]
pub struct Cancellation {
    token: CancelToken,
    id: u64,
}

impl Drop for Cancellation {
    fn drop(&mut self) {
        let mut wakers = self.token.0.lock();
        let index = wakers.entries.iter().position(|(id, _)| *id == self.id);
        let removed = index.map(|i| wakers.entries.swap_remove(i));
        drop(wakers);
        drop(removed); // not under the lock: what it holds may be the last of its kind
    }
}

/// Fails when `token` is cancelled.
pub(crate) fn check(token: Option<&CancelToken>) -> Result<()> {
    match token {
        Some(token) if token.is_cancelled() => Err(cancelled()),
        _ => Ok(()),
    }
}

pub(crate) fn cancelled() -> NalixError {
    NalixError::new(StatusCode::Cancelled, "Cancelled by the caller").with_reason(ProtocolReason::CANCELLED)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU32;

    use super::*;

    #[test]
    fn wakes_each_wait_once_and_none_that_is_over() {
        let token = CancelToken::new();
        let calls = Arc::new(AtomicU32::new(0));
        let register = |amount| {
            let calls = calls.clone();
            token.on_cancel(move || _ = calls.fetch_add(amount, Ordering::SeqCst))
        };
        let (_first, over, _last) = (register(1), register(10), register(100));
        drop(over);
        assert!(check(Some(&token)).is_ok() && check(None).is_ok());
        token.clone().cancel();
        token.cancel();
        assert_eq!(calls.load(Ordering::SeqCst), 101);
        assert_eq!(check(Some(&token)).unwrap_err().code, StatusCode::Cancelled);
        let _late = register(1000);
        assert_eq!(calls.load(Ordering::SeqCst), 1101);
        assert!(token.0.lock().entries.is_empty());
    }
}
