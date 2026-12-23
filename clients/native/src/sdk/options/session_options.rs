use std::sync::Arc;
use std::time::Duration;

use crate::abstractions::status::Result;
use crate::sdk::transport::Session;

/// The WebSocket subprotocol Nalix hosts are set up with.
pub const DEFAULT_SUBPROTOCOL: &str = "nalix.v1";

/// Receives a server static key that was trusted on first use.
pub type ServerKeyCallback = Arc<dyn Fn(&[u8; 32]) + Send + Sync>;
/// Runs during an automatic reconnect, on its thread. An error counts as a failed attempt.
pub type ReconnectHook = Arc<dyn Fn(&Session) -> Result<()> + Send + Sync>;

/// Configuration of a [`Session`]. Counterpart of Nalix.SDK.Options.TransportOptions.
#[derive(Clone)]
pub struct SessionOptions {
    /// `wss://host[:port]/path`, `ws://host[:port]/path` or `tcp://host:port`.
    pub url: String,
    /// The server's static key. Without it the key is trusted on first use, if `allow_tofu` permits.
    pub server_public_key: Option<[u8; 32]>,
    pub allow_tofu: bool,
    /// Store the key it is given and pass it as `server_public_key` next time.
    pub on_server_key_trusted: Option<ServerKeyCallback>,
    pub connect_timeout: Duration,
    /// Default timeout of a request.
    pub request_timeout: Duration,
    /// Largest frame sent or accepted, header included.
    pub max_message_size: usize,
    /// WebSocket subprotocol to request, [`DEFAULT_SUBPROTOCOL`] unless changed. Hosts without one are accepted too.
    pub subprotocol: Option<String>,
    /// DER certificates to trust for `wss://` besides the public ones.
    pub extra_root_certificates: Vec<Vec<u8>>,
    /// Payloads of at least this size are compressed when that saves 12.5 %. None turns compression off.
    pub compression_threshold: Option<usize>,

    pub resume_enabled: bool,
    pub resume_timeout: Duration,
    /// Whether a rejected resume is followed by a full handshake on a fresh connection.
    pub resume_fallback_to_handshake: bool,

    /// Reopen and re-authenticate a connection that was lost.
    pub auto_reconnect: bool,
    /// Wait before the first attempt; doubles for each further one, with +/-20 % jitter.
    pub reconnect_interval: Duration,
    pub max_reconnect_delay: Duration,
    /// 0 means no limit.
    pub max_reconnect_attempts: u32,
    /// Runs after a reconnect resumed the session.
    pub on_resumed: Option<ReconnectHook>,
    /// Runs after a reconnect needed a full handshake. The server knows nothing of the old session: log in again here.
    pub on_reauthenticate: Option<ReconnectHook>,

    /// Time between keep-alive pings. None turns them off.
    pub keep_alive_interval: Option<Duration>,
    pub keep_alive_timeout: Duration,
    /// Missed pongs in a row after which the connection counts as lost.
    pub keep_alive_miss_threshold: u32,
}

impl SessionOptions {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            server_public_key: None,
            allow_tofu: true,
            on_server_key_trusted: None,
            connect_timeout: Duration::from_secs(30),
            request_timeout: Duration::from_secs(5),
            max_message_size: 1024 * 1024,
            subprotocol: Some(DEFAULT_SUBPROTOCOL.to_owned()),
            extra_root_certificates: Vec::new(),
            compression_threshold: Some(512),
            resume_enabled: true,
            resume_timeout: Duration::from_secs(3),
            resume_fallback_to_handshake: true,
            auto_reconnect: false,
            reconnect_interval: Duration::from_millis(500),
            max_reconnect_delay: Duration::from_secs(30),
            max_reconnect_attempts: 0,
            on_resumed: None,
            on_reauthenticate: None,
            keep_alive_interval: None,
            keep_alive_timeout: Duration::from_secs(5),
            keep_alive_miss_threshold: 3,
        }
    }
}
