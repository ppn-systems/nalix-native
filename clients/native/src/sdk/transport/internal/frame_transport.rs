use std::net::TcpStream;
use std::time::Instant;

use tungstenite::http::Uri;

use super::tcp_transport::TcpTransport;
use super::websocket_transport::WebSocketTransport;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::sdk::options::SessionOptions;

/// An open connection that carries whole frames without blocking. The I/O loop knows only this trait; another
/// transport is another implementation plus one line in [`open`].
pub trait FrameTransport: Send {
    /// The socket to wait on.
    fn socket(&self) -> &TcpStream;
    /// Accepts a frame for sending.
    fn queue(&mut self, frame: Vec<u8>) -> Result<()>;
    /// Writes what is queued. Returns false when the socket cannot take more now.
    fn flush(&mut self) -> Result<bool>;
    /// The next frame, or None when none has arrived completely. Fails with the reason once the connection ended.
    fn receive(&mut self) -> Result<Option<Vec<u8>>>;
    /// Whether something waits for [`receive`](Self::receive) that the socket does not tell about any more. TLS also
    /// reads while it writes.
    fn has_received(&self) -> bool {
        false
    }
    /// Starts an orderly close; `receive` fails when the peer has completed it.
    fn begin_close(&mut self) -> Result<()>;
}

/// Opens the transport named by the URL scheme. Looking up the host name is not bound by `deadline`.
pub fn open(options: &SessionOptions, deadline: Instant) -> Result<Box<dyn FrameTransport>> {
    let invalid =
        |what: &str| NalixError::new(StatusCode::InvalidArgument, format!("Invalid URL {}: {what}", options.url));
    let uri: Uri = options.url.parse().map_err(|_| invalid("cannot be parsed"))?;
    let host = uri.host().ok_or_else(|| invalid("no host"))?;

    match uri.scheme_str() {
        Some("tcp") => {
            let port = uri.port_u16().ok_or_else(|| invalid("tcp:// needs a port"))?;
            Ok(Box::new(TcpTransport::connect(host, port, deadline, options.max_message_size)?))
        }
        Some(scheme @ ("ws" | "wss")) => {
            let port = uri.port_u16().unwrap_or(if scheme == "wss" { 443 } else { 80 });
            Ok(Box::new(WebSocketTransport::connect(options, host, port, scheme == "wss", deadline)?))
        }
        _ => Err(invalid("the scheme must be wss, ws or tcp")),
    }
}
