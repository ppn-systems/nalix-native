use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::time::Instant;

use super::frame_transport::FrameTransport;
use super::socket::{io_error, Socket};
use crate::abstractions::networking::protocols::ProtocolReason;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::environment::fragments::{split, FragmentAssembler, MAX_CHUNK_SIZE};

/// Each transport frame is preceded by its size (u16 LE), which counts the prefix itself.
const PREFIX_SIZE: usize = 2;

/// Frames over TCP, as TcpFrameSender / TcpFrameReader of Nalix.SDK put them on the wire. Large frames travel as
/// fragments.
pub struct TcpTransport {
    socket: Socket,
    inbound: Vec<u8>,
    outbound: Vec<u8>,
    written: usize,
    next_stream: u16,
    assembler: FragmentAssembler,
}

impl TcpTransport {
    pub fn connect(host: &str, port: u16, deadline: Instant, max_message_size: usize) -> Result<Self> {
        let mut socket = Socket::connect(host, port, deadline)?;
        socket.set_nonblocking()?;
        Ok(Self {
            socket,
            inbound: Vec::new(),
            outbound: Vec::new(),
            written: 0,
            next_stream: 1,
            assembler: FragmentAssembler::new(max_message_size),
        })
    }

    fn push(&mut self, frame: &[u8]) {
        let size = (PREFIX_SIZE + frame.len()) as u16; // at most MAX_CHUNK_SIZE plus headers
        self.outbound.extend_from_slice(&size.to_le_bytes());
        self.outbound.extend_from_slice(frame);
    }

    /// Cuts the next complete transport frame out of the receive buffer.
    fn next_frame(&mut self) -> Result<Option<Vec<u8>>> {
        let Some(prefix) = self.inbound.first_chunk::<PREFIX_SIZE>() else {
            return Ok(None);
        };
        let size = usize::from(u16::from_le_bytes(*prefix));
        if size < PREFIX_SIZE {
            return Err(NalixError::new(StatusCode::DataLoss, "Invalid TCP frame size")
                .with_reason(ProtocolReason::PROTOCOL_ERROR));
        }
        if self.inbound.len() < size {
            return Ok(None);
        }
        let frame = self.inbound[PREFIX_SIZE..size].to_vec();
        self.inbound.drain(..size);
        Ok(Some(frame))
    }
}

impl FrameTransport for TcpTransport {
    fn socket(&self) -> &TcpStream {
        self.socket.tcp()
    }

    fn queue(&mut self, frame: Vec<u8>) -> Result<()> {
        if frame.len() < MAX_CHUNK_SIZE {
            self.push(&frame);
        } else {
            for chunk in split(&frame, self.next_stream) {
                self.push(&chunk);
            }
            self.next_stream = self.next_stream.checked_add(1).unwrap_or(1);
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<bool> {
        while self.written < self.outbound.len() {
            match self.socket.write(&self.outbound[self.written..]) {
                Ok(n) => self.written += n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(false),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(io_error("Connection lost", &e)),
            }
        }
        self.outbound.clear();
        self.written = 0;
        Ok(true)
    }

    fn receive(&mut self) -> Result<Option<Vec<u8>>> {
        let mut buffer = [0u8; 16 * 1024];
        loop {
            while let Some(frame) = self.next_frame()? {
                if let Some(whole) = self.assembler.add(frame)? {
                    return Ok(Some(whole));
                }
            }
            match self.socket.read(&mut buffer) {
                Ok(0) => {
                    let closed = NalixError::new(StatusCode::Unavailable, "The server closed the connection");
                    return Err(closed.with_reason(ProtocolReason::REMOTE_CLOSED));
                }
                Ok(n) => self.inbound.extend_from_slice(&buffer[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(None),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(io_error("Connection lost", &e)),
            }
        }
    }

    fn begin_close(&mut self) -> Result<()> {
        self.socket.tcp().shutdown(Shutdown::Write).map_err(|e| io_error("Closing failed", &e))
    }
}
