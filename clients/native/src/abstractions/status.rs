use std::fmt;

use super::networking::protocols::{ProtocolAdvice, ProtocolReason};

/// Canonical status codes. The numbers are part of the C ABI.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatusCode {
    Ok = 0,
    Cancelled = 1,
    Unknown = 2,
    InvalidArgument = 3,
    DeadlineExceeded = 4,
    NotFound = 5,
    AlreadyExists = 6,
    PermissionDenied = 7,
    ResourceExhausted = 8,
    FailedPrecondition = 9,
    Aborted = 10,
    OutOfRange = 11,
    Unimplemented = 12,
    Internal = 13,
    Unavailable = 14,
    DataLoss = 15,
    Unauthenticated = 16,
}

/// What the server, or the transport, said about a failure.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatusDetails {
    pub reason: ProtocolReason,
    /// Set when the server rejected a request with a directive.
    pub advice: Option<ProtocolAdvice>,
    pub transient: bool,
    /// Milliseconds the server asked to wait before a retry; 0 when it gave no hint.
    pub retry_after_ms: u32,
    /// Request credit the server reported as left.
    pub credit: u16,
    /// WebSocket close code when the connection was closed.
    pub close_code: Option<u16>,
}

/// The failure of a Nalix operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NalixError {
    pub code: StatusCode,
    pub message: String,
    pub details: StatusDetails,
}

pub type Result<T> = std::result::Result<T, NalixError>;

impl NalixError {
    pub fn new(code: StatusCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), details: StatusDetails::default() }
    }

    pub fn with_reason(mut self, reason: ProtocolReason) -> Self {
        self.details.reason = reason;
        self
    }
}

impl fmt::Display for NalixError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}

impl std::error::Error for NalixError {}
