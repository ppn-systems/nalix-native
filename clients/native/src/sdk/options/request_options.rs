use std::time::{Duration, Instant};

use crate::abstractions::networking::protocols::ProtocolAdvice;
use crate::abstractions::status::{NalixError, StatusCode};

/// Options of a request. Matches Nalix.SDK.Options.RequestOptions.
#[derive(Debug, Clone)]
pub struct RequestOptions {
    /// How long one attempt waits for its reply. None uses `SessionOptions::request_timeout`.
    pub timeout: Option<Duration>,
    /// Extra attempts after one that timed out. For idempotent requests only: the server may have processed an attempt
    /// whose reply was lost.
    pub retry_count: u32,
    /// Wait before the first retry; doubles for each further one, with +/-20 % jitter.
    pub retry_delay: Duration,
    /// Also retry when the server rejects the request with advice RETRY.
    pub retry_on_rejection: bool,
    /// Cap on the wait a rejection asks for.
    pub max_retry_after: Duration,
    /// Budget for all attempts and waits together.
    pub deadline: Option<Duration>,
    /// Overrides whether the frame is encrypted. None encrypts once the session has a key.
    pub encrypt: Option<bool>,
}

impl Default for RequestOptions {
    fn default() -> Self {
        Self {
            timeout: None,
            retry_count: 0,
            retry_delay: Duration::ZERO,
            retry_on_rejection: false,
            max_retry_after: Duration::from_secs(30),
            deadline: None,
            encrypt: None,
        }
    }
}

impl RequestOptions {
    pub fn with_timeout(timeout: Duration) -> Self {
        Self { timeout: Some(timeout), ..Self::default() }
    }
}

/// Decides how long an attempt may take, whether a failure is retried, and after which wait.
pub(crate) struct RequestBudget<'a> {
    options: &'a RequestOptions,
    timeout: Duration,
    deadline: Option<Instant>,
}

impl<'a> RequestBudget<'a> {
    pub fn new(options: &'a RequestOptions, default_timeout: Duration) -> Self {
        Self {
            options,
            timeout: options.timeout.unwrap_or(default_timeout),
            deadline: options.deadline.map(|d| Instant::now() + d),
        }
    }

    /// Timeout of an attempt that starts now; zero when the deadline has passed.
    pub fn attempt_timeout(&self) -> Duration {
        self.remaining().map_or(self.timeout, |left| left.min(self.timeout))
    }

    /// The wait before retry number `retry` (from 1) after `error`, or None when `error` is final.
    pub fn retry_delay(&self, retry: u32, error: &NalixError, jitter: f64) -> Option<Duration> {
        let retryable = match error.details.advice {
            Some(advice) => self.options.retry_on_rejection && advice == ProtocolAdvice::RETRY,
            None => error.code == StatusCode::DeadlineExceeded,
        };
        if retry > self.options.retry_count || !retryable {
            return None;
        }
        let asked = Duration::from_millis(u64::from(error.details.retry_after_ms)).min(self.options.max_retry_after);
        let delay = backoff(self.options.retry_delay, Duration::MAX, retry, jitter).max(asked);
        self.remaining().is_none_or(|left| delay < left).then_some(delay)
    }

    fn remaining(&self) -> Option<Duration> {
        self.deadline.map(|d| d.saturating_duration_since(Instant::now()))
    }
}

/// `base` doubled for each attempt after the first, capped at `max`, then spread by `jitter` in -0.2..=0.2.
pub(crate) fn backoff(base: Duration, max: Duration, attempt: u32, jitter: f64) -> Duration {
    let delay = base.saturating_mul(1u32.checked_shl(attempt - 1).unwrap_or(u32::MAX)).min(max);
    Duration::try_from_secs_f64(delay.as_secs_f64() * (1.0 + jitter)).unwrap_or(delay)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rejection(advice: ProtocolAdvice, retry_after_ms: u32) -> NalixError {
        let mut error = NalixError::new(StatusCode::ResourceExhausted, "");
        error.details.advice = Some(advice);
        error.details.retry_after_ms = retry_after_ms;
        error
    }

    #[test]
    fn retries_only_what_was_asked_for() {
        let timeout = NalixError::new(StatusCode::DeadlineExceeded, "");
        let mut options = RequestOptions { retry_count: 1, ..Default::default() };
        let delay =
            |o: &RequestOptions, n, e: &NalixError| RequestBudget::new(o, Duration::ZERO).retry_delay(n, e, 0.0);
        assert_eq!(delay(&options, 1, &timeout), Some(Duration::ZERO));
        assert_eq!(delay(&options, 2, &timeout), None);
        assert_eq!(delay(&options, 1, &NalixError::new(StatusCode::Unavailable, "")), None);
        assert_eq!(delay(&options, 1, &rejection(ProtocolAdvice::RETRY, 5)), None);

        options.retry_on_rejection = true;
        options.max_retry_after = Duration::from_millis(100);
        assert_eq!(delay(&options, 1, &rejection(ProtocolAdvice::RETRY, 50)), Some(Duration::from_millis(50)));
        assert_eq!(delay(&options, 1, &rejection(ProtocolAdvice::RETRY, 5000)), Some(Duration::from_millis(100)));
        assert_eq!(delay(&options, 1, &rejection(ProtocolAdvice::DO_NOT_RETRY, 0)), None);
        options.deadline = Some(Duration::from_millis(60));
        assert_eq!(delay(&options, 1, &rejection(ProtocolAdvice::RETRY, 5000)), None, "would overrun the deadline");
    }

    #[test]
    fn backoff_doubles_up_to_the_cap() {
        let ms = Duration::from_millis;
        let delays: Vec<_> = (1..=4).map(|n| backoff(ms(100), ms(500), n, 0.0)).collect();
        assert_eq!(delays, [ms(100), ms(200), ms(400), ms(500)]);
        assert_eq!(backoff(ms(100), ms(500), 90, 0.2), ms(600));
    }
}
