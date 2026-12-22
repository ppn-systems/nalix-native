//! WebSocket connections: subprotocols, how they end, and TLS.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::Duration;

use nalix::*;
use tungstenite::protocol::{frame::coding::CloseCode, CloseFrame};
use tungstenite::{Message, WebSocket};

const WAIT: Duration = Duration::from_secs(5);
const HANG_UP: u16 = 0x0300;
const ECHO: u16 = 0x0301;

/// Serves one connection: echoes binary messages, after some that a client has to ignore, and calls `end` on HANG_UP.
fn serve<S: Read + Write>(stream: S, end: impl FnOnce(&mut WebSocket<S>)) {
    let Ok(mut socket) = tungstenite::accept(stream) else { return };
    while let Ok(message) = socket.read() {
        let Message::Binary(frame) = message else { continue };
        if Packet::decode(&frame).unwrap().opcode() == HANG_UP {
            end(&mut socket);
            while socket.read().is_ok() {}
            return;
        }
        socket.send(Message::Ping(vec![1])).unwrap();
        socket.send(Message::Text("not a packet".into())).unwrap();
        socket.send(Message::Binary(frame)).unwrap();
    }
}

fn connected(url: &str) -> Session {
    let mut options = SessionOptions::new(url);
    options.subprotocol = None;
    let session = Session::new(options).unwrap();
    session.connect().unwrap();
    session
}

/// Runs a request into a connection that ends with `end` and returns what both the request and the event report.
fn ended_by(end: impl FnOnce(&mut WebSocket<TcpStream>) + Send + 'static) -> NalixError {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("ws://{}/ws/", listener.local_addr().unwrap());
    thread::spawn(move || serve(listener.accept().unwrap().0, end));

    let session = connected(&url);
    let (sender, ended) = channel();
    session.on_disconnected(move |e| sender.send(e.clone()).unwrap()).detach();
    let echo = session.request(&Packet::new(ECHO, b"hello"), &RequestOptions::default()).unwrap();
    assert_eq!(echo.payload, b"hello");
    let failure = session.request(&Packet::new(HANG_UP, b""), &RequestOptions::default()).unwrap_err();
    let event = ended.recv_timeout(WAIT).unwrap();
    assert_eq!((event.code, event.details.close_code), (failure.code, failure.details.close_code));
    failure
}

#[test]
fn close_codes_tell_why_the_server_ended_the_connection() {
    use ProtocolReason as R;
    let cases = [
        (1000, StatusCode::Unavailable, R::REMOTE_CLOSED, false),
        (1001, StatusCode::Unavailable, R::SERVER_SHUTDOWN, true),
        (1008, StatusCode::PermissionDenied, R::FORBIDDEN, false),
        (1009, StatusCode::ResourceExhausted, R::MESSAGE_TOO_LARGE, false),
        (1011, StatusCode::Internal, R::INTERNAL_ERROR, false),
    ];
    for (code, status, reason, transient) in cases {
        let error = ended_by(move |socket| {
            socket.close(Some(CloseFrame { code: CloseCode::from(code), reason: "because".into() })).unwrap();
        });
        assert_eq!((error.code, error.details.reason, error.details.transient), (status, reason, transient), "{code}");
        assert_eq!(error.details.close_code, Some(code));
        assert!(error.message.contains("because"), "{}", error.message);
    }
}

#[test]
fn a_connection_that_drops_without_a_close_frame_counts_as_reset() {
    let error = ended_by(|socket| socket.get_ref().shutdown(std::net::Shutdown::Both).unwrap());
    assert_eq!(error.code, StatusCode::Unavailable);
    assert_eq!(error.details.reason, ProtocolReason::CONNECTION_RESET);
    assert!(error.details.transient);
    assert_eq!(error.details.close_code, Some(1006));
}

#[cfg(feature = "tls")]
mod tls {
    use std::sync::Arc;

    use super::*;

    #[allow(deprecated)] // the provider the SDK uses
    /// Starts a host for `localhost` and returns its port and its self-signed certificate.
    fn host() -> (u16, Vec<u8>) {
        let identity = rcgen::generate_simple_self_signed(["localhost".to_owned()]).unwrap();
        let certificate = identity.cert.der().to_vec();
        let key = rustls::pki_types::PrivateKeyDer::try_from(identity.key_pair.serialize_der()).unwrap();
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![identity.cert.der().clone()], key)
            .unwrap();
        let config = Arc::new(config);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let connection = rustls::ServerConnection::new(config.clone()).unwrap();
                thread::spawn(move || {
                    serve(rustls::StreamOwned::new(connection, stream), |socket| {
                        socket.get_ref().sock.shutdown(std::net::Shutdown::Both).unwrap();
                    });
                });
            }
        });
        (port, certificate)
    }

    fn session(host: &str, port: u16, certificates: Vec<Vec<u8>>) -> Session {
        let mut options = SessionOptions::new(format!("wss://{host}:{port}/ws/"));
        options.subprotocol = None;
        options.extra_root_certificates = certificates;
        Session::new(options).unwrap()
    }

    #[test]
    fn packets_of_every_size_pass_a_trusted_connection() {
        let (port, certificate) = host();
        let session = session("localhost", port, vec![certificate]);
        session.connect().unwrap();
        for size in [0, 1, 16_384, 16_385, 900_000] {
            let payload: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
            let reply = session.request(&Packet::new(ECHO, payload.clone()), &RequestOptions::default()).unwrap();
            assert!(reply.payload == payload, "echo of {size} bytes differs");
        }
        let error = session.request(&Packet::new(HANG_UP, b""), &RequestOptions::default()).unwrap_err();
        assert_eq!(error.details.reason, ProtocolReason::CONNECTION_RESET, "{}", error.message);
    }

    #[test]
    fn a_certificate_that_is_unknown_or_of_another_host_is_refused() {
        let (port, certificate) = host();
        for session in [session("localhost", port, vec![]), session("127.0.0.1", port, vec![certificate])] {
            let error = session.connect().unwrap_err();
            assert_eq!(error.code, StatusCode::Unavailable);
            assert_eq!(error.details.reason, ProtocolReason::TLS_HANDSHAKE_FAILED, "{}", error.message);
            assert!(!session.is_connected());
        }
    }
}

/// Answers WebSocket upgrades with `subprotocol`, or without one, and reports what was requested.
fn websocket_host(subprotocol: Option<&'static str>) -> (String, Receiver<Option<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("ws://{}/ws/", listener.local_addr().unwrap());
    let (sender, requested) = channel();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            let request = String::from_utf8(request).unwrap();
            let header = |name: &str| {
                let line = request.lines().find(|l| l.to_lowercase().starts_with(name))?;
                Some(line.split_once(':')?.1.trim().to_owned())
            };
            assert!(request.starts_with("GET /ws/ "));
            let accept = tungstenite::handshake::derive_accept_key(header("sec-websocket-key").unwrap().as_bytes());
            let protocol = subprotocol.map_or(String::new(), |p| format!("Sec-WebSocket-Protocol: {p}\r\n"));
            let _ = sender.send(header("sec-websocket-protocol"));
            write!(
                stream,
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
                 Sec-WebSocket-Accept: {accept}\r\n{protocol}\r\n"
            )
            .unwrap();
            thread::spawn(move || while stream.read(&mut [0; 64]).is_ok_and(|n| n > 0) {});
        }
    });
    (url, requested)
}

#[test]
fn websocket_subprotocol_is_negotiated_or_done_without() {
    let nalix = || Some("nalix.v1".to_owned());
    let (url, requested) = websocket_host(Some("nalix.v1"));
    let session = Session::new(SessionOptions::new(url)).unwrap();
    session.connect().unwrap();
    assert!(session.is_connected());
    assert_eq!(requested.try_iter().collect::<Vec<_>>(), [nalix()]);

    let (url, requested) = websocket_host(None);
    let mut options = SessionOptions::new(url);
    Session::new(options.clone()).unwrap().connect().unwrap();
    assert_eq!(requested.try_iter().collect::<Vec<_>>(), [nalix(), None]);
    options.subprotocol = None;
    Session::new(options).unwrap().connect().unwrap();
    assert_eq!(requested.try_iter().collect::<Vec<_>>(), [None]);

    let (url, _requested) = websocket_host(Some("other"));
    let error = Session::new(SessionOptions::new(url)).unwrap().connect().unwrap_err();
    assert_eq!(error.details.reason, ProtocolReason::PROTOCOL_ERROR);
}
