use std::time::Duration;

/// Options of a streamed reply.
#[derive(Debug, Clone, Default)]
pub struct StreamOptions {
    /// Overrides whether the request is encrypted.
    pub encrypt: Option<bool>,
    /// Longest wait for the next packet. None waits as long as the session is connected: a server that fails halfway
    /// has no way to say so, so set it where that matters.
    pub inactivity_timeout: Option<Duration>,
}

/// Options for receiving a whole stream at once. The defaults are those of CollectStreamAsync.
#[derive(Debug, Clone)]
pub struct CollectOptions {
    /// Overrides whether the request is encrypted.
    pub encrypt: Option<bool>,
    /// How long one attempt may take. None sets no limit.
    pub timeout: Option<Duration>,
    /// Attempts in all. Only one that timed out is repeated.
    pub max_attempts: u32,
}

impl Default for CollectOptions {
    fn default() -> Self {
        Self { encrypt: None, timeout: Some(Duration::from_secs(9)), max_attempts: 2 }
    }
}
