//! Nalix client core.
//!
//! One code base serves every native platform: Rust programs use this crate directly, everything else links the
//! `cdylib` / `staticlib` through the C ABI in `include/nalix.h` (module [`ffi`]).
//!
//! The modules mirror the .NET projects, and each only uses the ones before it:
//! [`abstractions`] <- [`environment`] <- [`codec`] <- [`sdk`] <- [`ffi`].
//!
//! ```no_run
//! use nalix::{Packet, RequestOptions, Session, SessionOptions};
//!
//! # fn main() -> nalix::Result<()> {
//! let session = Session::new(SessionOptions::new("wss://example.com/ws/"))?;
//! session.connect_with_resume()?; // connect, then resume or handshake
//! let reply = session.request(&Packet::new(0x0200, b"hello"), &RequestOptions::default())?;
//! println!("{} bytes", reply.payload.len());
//! session.disconnect();
//! # Ok(())
//! # }
//! ```

pub mod abstractions;
pub mod codec;
pub mod environment;
pub mod ffi;
pub mod sdk;

pub use abstractions::networking::message::{PacketMessage, StreamMessage};
pub use abstractions::networking::packets::{flags, priority, Packet, PacketHeader};
pub use abstractions::networking::protocols::{
    ControlFlags, ControlType, ProtocolAdvice, ProtocolOpCode, ProtocolReason,
};
pub use abstractions::security::CipherSuiteType;
pub use abstractions::status::{NalixError, Result, StatusCode, StatusDetails};
pub use sdk::options::{CollectOptions, RequestOptions, SessionOptions, StreamOptions};
pub use sdk::transport::{
    ConnectOutcome, ConnectivityState, HandshakeResult, PacketChannel, PacketStream, Session, SessionState, StreamPart,
    Subscription, TimeSyncResult,
};

/// The Nalix release whose wire protocol this crate implements.
pub const NALIX_TARGET_VERSION: &str = "14.4.5";
