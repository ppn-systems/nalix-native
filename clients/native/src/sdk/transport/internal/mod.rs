pub mod caller;
pub mod connection;
pub mod core;
pub mod event_dispatcher;
pub mod frame_transport;
pub mod keep_alive;
pub mod packet_routes;
pub mod pending_requests;
pub mod reconnect;
pub mod socket;
pub mod tcp_transport;
pub mod websocket_transport;

use std::thread::ThreadId;

use crate::abstractions::status::{NalixError, Result, StatusCode};

/// Starts a named background thread.
pub(crate) fn spawn(name: &str, run: impl FnOnce() + Send + 'static) -> Result<ThreadId> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(run)
        .map(|handle| handle.thread().id())
        .map_err(|e| NalixError::new(StatusCode::ResourceExhausted, format!("Cannot start thread {name}: {e}")))
}
