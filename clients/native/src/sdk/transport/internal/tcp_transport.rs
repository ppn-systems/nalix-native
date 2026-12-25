use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::ops::Range;
use std::time::Instant;

use super::frame_transport::FrameTransport;
use super::socket::{io_error, Socket};
use crate::abstractions::networking::protocols::ProtocolReason;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::environment::fragments::{is_chunk, split, FragmentAssembler, MAX_CHUNK_SIZE};

/// Each transport frame is preceded by its size (u16 LE), which counts the prefix itself.
const PREFIX_SIZE: usize = 2;
/// Room for the largest transport frame, whose size has 16 bits.
const INBOUND_SIZE: usize = 1 << 16;

/// Frames over TCP, as TcpFrameSender / TcpFrameReader of Nalix.SDK put them on the wire. Large frames travel as
/// fragments.
pub struct TcpTransport {
    socket: Socket,
    inbound: Box<[u8]>,
    /// The part of `inbound` that is received and not yet taken.
    unread: Range<usize>,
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
            inbound: vec![0; INBOUND_SIZE].into(),
            unread: 0..0,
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

    /// Finds the next complete transport frame in the receive buffer and takes it.
    fn next_frame(&mut self) -> Result<Option<Range<usize>>> {
        let unread = &self.inbound[self.unread.clone()];
        let Some(prefix) = unread.first_chunk::<PREFIX_SIZE>() else {
            return Ok(None);
        };
        let size = usize::from(u16::from_le_bytes(*prefix));
        if size < PREFIX_SIZE {
            return Err(NalixError::new(StatusCode::DataLoss, "Invalid TCP frame size")
                .with_reason(ProtocolReason::PROTOCOL_ERROR));
        }
        if unread.len() < size {
            return Ok(None);
        }
        let start = self.unread.start;
        self.unread.start += size;
        Ok(Some(start + PREFIX_SIZE..start + size))
    }

    /// Moves an incomplete frame to the front, which leaves room for the rest of it.
    fn make_room(&mut self) {
        self.inbound.copy_within(self.unread.clone(), 0);
        self.unread = 0..self.unread.len();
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
        loop {
            while let Some(frame) = self.next_frame()? {
                let frame = &self.inbound[frame];
                if !is_chunk(frame) {
                    return Ok(Some(frame.to_vec()));
                }
                if let Some(whole) = self.assembler.add_chunk(frame)? {
                    return Ok(Some(whole));
                }
            }
            self.make_room();
            match self.socket.read(&mut self.inbound[self.unread.end..]) {
                Ok(0) => {
                    let closed = NalixError::new(StatusCode::Unavailable, "The server closed the connection");
                    return Err(closed.with_reason(ProtocolReason::REMOTE_CLOSED));
                }
                Ok(n) => self.unread.end += n,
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

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::thread;
    use std::time::Duration;

    use super::*;

    #[test]
    fn frames_of_every_size_arrive_whole_wherever_they_end_in_the_buffer() {
        let sizes = [65_533, 1, 40_000, 40_000, 0, 65_533, 65_533, 30_000, 7];
        // No byte has the bit that marks a fragment.
        let frames: Vec<Vec<u8>> = sizes.iter().enumerate().map(|(i, &n)| vec![i as u8 * 16; n]).collect();
        let bytes: Vec<u8> =
            frames.iter().flat_map(|f| [&((f.len() + PREFIX_SIZE) as u16).to_le_bytes()[..], f].concat()).collect();
        // All at once, and in pieces that end in the middle of frames and of their sizes.
        for piece in [bytes.len(), 9_973] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            let port = listener.local_addr().unwrap().port();
            let mut transport = TcpTransport::connect("127.0.0.1", port, deadline, 1 << 20).unwrap();
            let (mut server, _) = listener.accept().unwrap();
            let bytes = bytes.clone();
            let sender = thread::spawn(move || {
                bytes.chunks(piece).for_each(|chunk| server.write_all(chunk).unwrap());
                server
            });
            let mut received = Vec::new();
            while received.len() < frames.len() {
                assert!(Instant::now() < deadline, "only {} frames arrived", received.len());
                match transport.receive().unwrap() {
                    Some(frame) => received.push(frame),
                    None => thread::sleep(Duration::from_millis(1)),
                }
            }
            assert!(received == frames);
            drop(sender.join().unwrap());
        }
    }
}
