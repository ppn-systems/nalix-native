use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use crate::abstractions::networking::protocols::ProtocolReason;
use crate::abstractions::status::{NalixError, Result, StatusCode};

/// A TCP socket that first works in blocking mode up to a deadline (TLS and WebSocket handshakes) and is then switched
/// to non-blocking mode for the I/O thread.
pub struct Socket {
    tcp: TcpStream,
    deadline: Option<Instant>,
}

impl Socket {
    pub fn connect(host: &str, port: u16, deadline: Instant) -> Result<Self> {
        let host = host.trim_start_matches('[').trim_end_matches(']');
        let addresses = (host, port).to_socket_addrs().map_err(|e| {
            NalixError::new(StatusCode::Unavailable, format!("Cannot resolve {host}: {e}"))
                .with_reason(ProtocolReason::DNS_FAILURE)
        })?;

        let mut failure = NalixError::new(StatusCode::Unavailable, format!("{host} has no address"));
        for address in addresses {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(timed_out());
            }
            match TcpStream::connect_timeout(&address, left) {
                Ok(tcp) => {
                    let _ = tcp.set_nodelay(true);
                    return Ok(Self { tcp, deadline: Some(deadline) });
                }
                Err(e) => failure = io_error("Cannot connect", &e),
            }
        }
        Err(failure)
    }

    pub fn set_nonblocking(&mut self) -> Result<()> {
        self.deadline = None;
        self.tcp.set_nonblocking(true).map_err(|e| io_error("Cannot configure the socket", &e))
    }

    pub fn tcp(&self) -> &TcpStream {
        &self.tcp
    }

    /// Bounds the next blocking call by what is left until the deadline.
    fn arm(&self) -> io::Result<()> {
        if let Some(deadline) = self.deadline {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let left = Some(left.max(Duration::from_millis(1)));
            self.tcp.set_read_timeout(left)?;
            self.tcp.set_write_timeout(left)?;
        }
        Ok(())
    }

    /// A blocking call that ran into its timeout reports WouldBlock on Unix; tell it apart from non-blocking mode.
    fn check<T>(&self, result: io::Result<T>) -> io::Result<T> {
        match result {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && self.deadline.is_some() => {
                Err(io::ErrorKind::TimedOut.into())
            }
            other => other,
        }
    }
}

impl Read for Socket {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.arm()?;
        let result = self.tcp.read(buf);
        self.check(result)
    }
}

impl Write for Socket {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.arm()?;
        let result = self.tcp.write(buf);
        self.check(result)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}

pub fn timed_out() -> NalixError {
    NalixError::new(StatusCode::DeadlineExceeded, "Connecting timed out").with_reason(ProtocolReason::TIMEOUT)
}

pub fn io_error(what: &str, error: &io::Error) -> NalixError {
    let reason = match error.kind() {
        io::ErrorKind::TimedOut => return timed_out(),
        io::ErrorKind::ConnectionRefused => ProtocolReason::CONNECTION_REFUSED,
        io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted | io::ErrorKind::BrokenPipe => {
            ProtocolReason::CONNECTION_RESET
        }
        io::ErrorKind::InvalidData => ProtocolReason::TLS_HANDSHAKE_FAILED, // rustls reports its errors this way
        _ => ProtocolReason::NETWORK_ERROR,
    };
    let mut failure = NalixError::new(StatusCode::Unavailable, format!("{what}: {error}")).with_reason(reason);
    failure.details.transient = error.kind() != io::ErrorKind::InvalidData;
    failure
}
