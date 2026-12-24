use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Instant;

use tungstenite::client::{client_with_config, IntoClientRequest};
use tungstenite::error::{ProtocolError, SubProtocolError};
use tungstenite::http::HeaderValue;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tungstenite::{Error as WsError, HandshakeError, Message, WebSocket};

use super::frame_transport::FrameTransport;
use super::socket::{io_error, Socket};
use crate::abstractions::networking::protocols::ProtocolReason;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::sdk::options::SessionOptions;

enum Stream {
    Plain(Socket),
    #[cfg(feature = "tls")]
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, Socket>>),
}

impl Stream {
    fn socket(&self) -> &Socket {
        match self {
            Self::Plain(socket) => socket,
            #[cfg(feature = "tls")]
            Self::Tls(tls) => &tls.sock,
        }
    }

    fn socket_mut(&mut self) -> &mut Socket {
        match self {
            Self::Plain(socket) => socket,
            #[cfg(feature = "tls")]
            Self::Tls(tls) => &mut tls.sock,
        }
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(socket) => socket.read(buf),
            #[cfg(feature = "tls")]
            Self::Tls(tls) => tls.read(buf),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(socket) => socket.write(buf),
            #[cfg(feature = "tls")]
            Self::Tls(tls) => match tls.write(buf) {
                // rustls takes nothing while its buffer is full; tungstenite would read 0 as a closed connection.
                Ok(0) if !buf.is_empty() => Err(io::ErrorKind::WouldBlock.into()),
                result => result,
            },
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(socket) => socket.flush(),
            #[cfg(feature = "tls")]
            Self::Tls(tls) => tls.flush(),
        }
    }
}

/// Frames as binary WebSocket messages, over TLS for `wss://`.
pub struct WebSocketTransport {
    ws: WebSocket<Stream>,
}

impl WebSocketTransport {
    pub fn connect(options: &SessionOptions, host: &str, port: u16, tls: bool, deadline: Instant) -> Result<Self> {
        let requested = options.subprotocol.as_deref().filter(|p| !p.trim().is_empty());
        match Self::open(options, requested, host, port, tls, deadline)? {
            Some(transport) => Ok(transport),
            // The host has no subprotocol. RFC 6455 allows that answer and .NET clients accept it, but the library
            // does not, so ask again without one.
            None => Self::open(options, None, host, port, tls, deadline)?
                .ok_or_else(|| NalixError::new(StatusCode::Internal, "Subprotocol negotiation failed")),
        }
    }

    /// None means that the host did not answer the request for a subprotocol.
    fn open(
        options: &SessionOptions,
        subprotocol: Option<&str>,
        host: &str,
        port: u16,
        tls: bool,
        deadline: Instant,
    ) -> Result<Option<Self>> {
        let invalid = |e: &dyn std::fmt::Display| NalixError::new(StatusCode::InvalidArgument, e.to_string());
        let mut request = options.url.as_str().into_client_request().map_err(|e| invalid(&e))?;
        if let Some(subprotocol) = subprotocol {
            let value = HeaderValue::from_str(subprotocol).map_err(|e| invalid(&e))?;
            request.headers_mut().insert("Sec-WebSocket-Protocol", value);
        }

        let socket = Socket::connect(host, port, deadline)?;
        let stream = if tls { start_tls(options, host, socket)? } else { Stream::Plain(socket) };
        let config = WebSocketConfig {
            max_message_size: Some(options.max_message_size),
            max_frame_size: Some(options.max_message_size),
            ..Default::default()
        };
        let mut ws = match client_with_config(request, stream, Some(config)) {
            Ok((ws, _)) => ws,
            Err(HandshakeError::Failure(WsError::Protocol(ProtocolError::SecWebSocketSubProtocolError(
                SubProtocolError::NoSubProtocol,
            )))) => return Ok(None),
            Err(HandshakeError::Failure(e)) => return Err(ws_error("WebSocket handshake failed", e)),
            Err(HandshakeError::Interrupted(_)) => return Err(super::socket::timed_out()),
        };
        ws.get_mut().socket_mut().set_nonblocking()?;
        Ok(Some(Self { ws }))
    }
}

#[cfg(feature = "tls")]
#[allow(deprecated)] // ring: the alternative, aws-lc, needs a C toolchain for every target
fn start_tls(options: &SessionOptions, host: &str, socket: Socket) -> Result<Stream> {
    use std::sync::Arc;

    let failed = |e: &dyn std::fmt::Display| {
        NalixError::new(StatusCode::Unavailable, format!("TLS setup failed: {e}"))
            .with_reason(ProtocolReason::TLS_HANDSHAKE_FAILED)
    };
    let mut roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    for certificate in &options.extra_root_certificates {
        roots.add(certificate.clone().into()).map_err(|e| failed(&e))?;
    }
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| failed(&e))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = host.trim_start_matches('[').trim_end_matches(']').to_owned();
    let name = rustls::pki_types::ServerName::try_from(name).map_err(|e| failed(&e))?;
    let connection = rustls::ClientConnection::new(Arc::new(config), name).map_err(|e| failed(&e))?;
    Ok(Stream::Tls(Box::new(rustls::StreamOwned::new(connection, socket))))
}

/// Whether `certificate` can serve as a trusted root.
#[cfg(feature = "tls")]
pub fn check_certificate(certificate: &[u8]) -> Result<()> {
    rustls::RootCertStore::empty()
        .add(certificate.into())
        .map_err(|e| NalixError::new(StatusCode::InvalidArgument, format!("Not a DER certificate: {e}")))
}

#[cfg(not(feature = "tls"))]
pub fn check_certificate(_certificate: &[u8]) -> Result<()> {
    Err(no_tls())
}

#[cfg(not(feature = "tls"))]
fn start_tls(_options: &SessionOptions, _host: &str, _socket: Socket) -> Result<Stream> {
    Err(no_tls())
}

#[cfg(not(feature = "tls"))]
fn no_tls() -> NalixError {
    NalixError::new(StatusCode::Unimplemented, "This build has no TLS support (cargo feature `tls`)")
}

impl FrameTransport for WebSocketTransport {
    fn socket(&self) -> &TcpStream {
        self.ws.get_ref().socket().tcp()
    }

    fn queue(&mut self, frame: Vec<u8>) -> Result<()> {
        match self.ws.write(Message::Binary(frame)) {
            Ok(()) => Ok(()),
            // The frame is buffered; flush() writes the rest.
            Err(WsError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => Ok(()),
            Err(e) => Err(ws_error("Connection lost", e)),
        }
    }

    fn flush(&mut self) -> Result<bool> {
        match self.ws.flush() {
            Ok(()) => Ok(true),
            Err(WsError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => Ok(false),
            Err(e) => Err(ws_error("Connection lost", e)),
        }
    }

    fn receive(&mut self) -> Result<Option<Vec<u8>>> {
        loop {
            match self.ws.read() {
                Ok(Message::Binary(frame)) => return Ok(Some(frame)),
                Ok(Message::Close(frame)) => {
                    let _ = self.ws.flush(); // answers the close frame
                    return Err(closed(frame));
                }
                Ok(_) => {} // text is not part of the protocol; pings are answered by the library
                Err(WsError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => return Ok(None),
                Err(e) => return Err(ws_error("Connection lost", e)),
            }
        }
    }

    #[cfg(feature = "tls")]
    fn has_received(&self) -> bool {
        // rustls stops reading while it holds something decrypted.
        matches!(self.ws.get_ref(), Stream::Tls(tls) if !tls.conn.wants_read())
    }

    fn begin_close(&mut self) -> Result<()> {
        let frame = CloseFrame { code: CloseCode::Normal, reason: "Client disconnected".into() };
        match self.ws.close(Some(frame)) {
            Ok(()) => Ok(()),
            Err(WsError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => Ok(()),
            Err(e) => Err(ws_error("Closing failed", e)),
        }
    }
}

/// The error requests fail with when the server closed the connection. Nalix hosts send 1000 for a normal close, 1001
/// when they shut down and 1009 for a message above their limit. 1006 stands for a connection that broke off without a
/// close frame.
fn closed(frame: Option<CloseFrame>) -> NalixError {
    let (code, text) = frame.map_or((1005, String::new()), |f| (u16::from(f.code), f.reason.into_owned()));
    let (status, reason, transient) = match code {
        1001 => (StatusCode::Unavailable, ProtocolReason::SERVER_SHUTDOWN, true),
        1006 => (StatusCode::Unavailable, ProtocolReason::CONNECTION_RESET, true),
        1008 => (StatusCode::PermissionDenied, ProtocolReason::FORBIDDEN, false),
        1009 => (StatusCode::ResourceExhausted, ProtocolReason::MESSAGE_TOO_LARGE, false),
        1011 => (StatusCode::Internal, ProtocolReason::INTERNAL_ERROR, false),
        _ => (StatusCode::Unavailable, ProtocolReason::REMOTE_CLOSED, false),
    };
    let mut error =
        NalixError::new(status, format!("The server closed the connection ({code} {text})")).with_reason(reason);
    error.details.transient = transient;
    error.details.close_code = Some(code);
    error
}

fn broken_off() -> NalixError {
    closed(Some(CloseFrame { code: CloseCode::Abnormal, reason: "no close frame".into() }))
}

fn ws_error(what: &str, error: WsError) -> NalixError {
    match error {
        WsError::Io(e) if e.kind() == io::ErrorKind::UnexpectedEof => broken_off(),
        WsError::Io(e) => io_error(what, &e),
        WsError::Protocol(ProtocolError::ResetWithoutClosingHandshake) => broken_off(),
        WsError::ConnectionClosed | WsError::AlreadyClosed => closed(None),
        WsError::Capacity(e) => NalixError::new(StatusCode::ResourceExhausted, format!("{what}: {e}"))
            .with_reason(ProtocolReason::MESSAGE_TOO_LARGE),
        e => {
            NalixError::new(StatusCode::Unavailable, format!("{what}: {e}")).with_reason(ProtocolReason::PROTOCOL_ERROR)
        }
    }
}

#[cfg(all(test, feature = "tls"))]
mod tests {
    use std::net::TcpListener;
    use std::sync::mpsc::channel;
    use std::sync::Arc;
    use std::time::Duration;

    use super::*;

    /// Accepts one connection, sends a frame when it is told to, and never reads.
    #[allow(deprecated)] // the provider the SDK uses
    fn deaf_host() -> (SessionOptions, u16, std::sync::mpsc::Sender<Vec<u8>>) {
        let identity = rcgen::generate_simple_self_signed(["localhost".to_owned()]).unwrap();
        let key = rustls::pki_types::PrivateKeyDer::try_from(identity.key_pair.serialize_der()).unwrap();
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![identity.cert.der().clone()], key)
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (sender, frames) = channel::<Vec<u8>>();
        std::thread::spawn(move || {
            let connection = rustls::ServerConnection::new(Arc::new(config)).unwrap();
            let stream = rustls::StreamOwned::new(connection, listener.accept().unwrap().0);
            let mut socket = tungstenite::accept(stream).unwrap();
            for frame in frames {
                socket.send(Message::Binary(frame)).unwrap();
            }
        });
        let mut options = SessionOptions::new(format!("wss://localhost:{port}/"));
        options.extra_root_certificates = vec![identity.cert.der().to_vec()];
        (options, port, sender)
    }

    #[test]
    fn what_arrives_while_it_writes_is_not_forgotten() {
        let (options, port, sender) = deaf_host();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut transport =
            WebSocketTransport::open(&options, None, "localhost", port, true, deadline).unwrap().unwrap();
        let mut is_full = || {
            transport.queue(vec![0; 1_000_000]).unwrap();
            std::thread::sleep(Duration::from_millis(20)); // the system may move some of it on
            !transport.flush().unwrap()
        };
        while !(is_full() && is_full()) {}
        assert!(!transport.has_received());

        sender.send(vec![7]).unwrap();
        while transport.socket().peek(&mut [0]).is_err() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!transport.flush().unwrap());
        assert!(transport.socket().peek(&mut [0]).is_err(), "it did not read; is has_received() needed?");
        assert!(transport.has_received());
        assert_eq!(transport.receive().unwrap(), Some(vec![7]));
        assert!(!transport.has_received());
    }
}
