use std::collections::VecDeque;
use std::net::Shutdown;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use polling::{Event, Events, Poller};

use super::frame_transport::FrameTransport;
use super::spawn;
use crate::abstractions::status::{NalixError, Result, StatusCode};

/// Bytes that may wait for the network before sending fails.
const MAX_QUEUED_BYTES: usize = 16 * 1024 * 1024;
/// Frames received before the send queue gets its turn again.
const MAX_FRAMES_PER_ROUND: usize = 64;

/// Receives what happens on a connection, on its I/O thread. Must not block.
pub trait ConnectionHandler: Send {
    fn on_frame(&self, frame: &[u8]);
    /// The connection ended although this side had not let go of it.
    fn on_lost(&self, error: NalixError);
}

#[derive(Default)]
struct Mailbox {
    frames: VecDeque<Vec<u8>>,
    bytes: usize,
    close_by: Option<Instant>,
    abandoned: bool,
    finished: bool,
}

struct Shared {
    mailbox: Mutex<Mailbox>,
    finished: Condvar,
    poller: Poller,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Mailbox> {
        self.mailbox.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wake(&self) {
        let _ = self.poller.notify();
    }
}

/// One open transport and the thread that drives it. A reconnect makes a new one.
pub struct Connection {
    shared: Arc<Shared>,
}

impl Connection {
    pub fn start(transport: Box<dyn FrameTransport>, handler: Box<dyn ConnectionHandler>) -> Result<Self> {
        let poller = Poller::new().map_err(|e| NalixError::new(StatusCode::Internal, format!("Cannot poll: {e}")))?;
        let shared = Arc::new(Shared { mailbox: Mutex::default(), finished: Condvar::new(), poller });
        let io = IoLoop { shared: shared.clone(), transport, handler };
        spawn("nalix-io", move || io.run())?;
        Ok(Self { shared })
    }

    /// Queues a frame. Frames leave in the order of the calls.
    pub fn send(&self, frame: Vec<u8>) -> Result<()> {
        let mut mailbox = self.shared.lock();
        if mailbox.finished || mailbox.close_by.is_some() {
            return Err(NalixError::new(StatusCode::Unavailable, "The connection is closed"));
        }
        if mailbox.bytes + frame.len() > MAX_QUEUED_BYTES {
            return Err(NalixError::new(StatusCode::ResourceExhausted, "The send queue is full"));
        }
        mailbox.bytes += frame.len();
        mailbox.frames.push_back(frame);
        drop(mailbox);
        self.shared.wake();
        Ok(())
    }

    /// Sends what is queued, closes in an orderly way and waits for the peer to do the same, at most `timeout`.
    pub fn close(self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        let mut mailbox = self.shared.lock();
        mailbox.close_by = Some(deadline);
        self.shared.wake();
        while !mailbox.finished {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            mailbox = self.shared.finished.wait_timeout(mailbox, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    /// As [`close`](Self::close), but does not wait: the I/O thread finishes on its own.
    pub fn release(self, timeout: Duration) {
        self.shared.lock().close_by = Some(Instant::now() + timeout);
        self.shared.wake();
    }
}

impl Drop for Connection {
    /// Lets go of the connection at once, unless it is closing already. The handler hears nothing more.
    fn drop(&mut self) {
        let mut mailbox = self.shared.lock();
        mailbox.abandoned = mailbox.close_by.is_none();
        drop(mailbox);
        self.shared.wake();
    }
}

struct IoLoop {
    shared: Arc<Shared>,
    transport: Box<dyn FrameTransport>,
    handler: Box<dyn ConnectionHandler>,
}

impl IoLoop {
    fn run(mut self) {
        let end = self.drive();
        let _ = self.transport.socket().shutdown(Shutdown::Both);

        let mut mailbox = self.shared.lock();
        mailbox.finished = true;
        let expected = mailbox.abandoned || mailbox.close_by.is_some();
        drop(mailbox);
        self.shared.finished.notify_all();
        if let (Err(error), false) = (end, expected) {
            self.handler.on_lost(error);
        }
    }

    /// Runs until the connection ends. Ok means this side let go of it.
    fn drive(&mut self) -> Result<()> {
        let failed = |e: std::io::Error| NalixError::new(StatusCode::Internal, format!("Polling failed: {e}"));
        // SAFETY: the socket is removed from the poller below, before `transport` can be dropped.
        unsafe { self.shared.poller.add(self.transport.socket(), Event::readable(0)) }.map_err(failed)?;
        let end = self.pump(&failed);
        let _ = self.shared.poller.delete(self.transport.socket());
        end
    }

    fn write(&mut self, frame: Vec<u8>) -> Result<bool> {
        self.transport.queue(frame)?;
        self.transport.flush()
    }

    /// Writing failed. The peer may have said why just before: deliver what still arrives and prefer its reason.
    fn explain(&mut self, write_error: NalixError) -> NalixError {
        loop {
            match self.transport.receive() {
                Ok(Some(frame)) => self.handler.on_frame(&frame),
                Ok(None) => return write_error,
                Err(reason) => return reason,
            }
        }
    }

    fn pump(&mut self, failed: &dyn Fn(std::io::Error) -> NalixError) -> Result<()> {
        let mut events = Events::new();
        let mut closing = false;
        loop {
            let mut flushed = self.transport.flush().map_err(|e| self.explain(e))?;
            let mut close_by = None;
            // Take new frames only when the previous ones are written, so that the queue limit means something.
            while flushed {
                let mut mailbox = self.shared.lock();
                if mailbox.abandoned {
                    return Ok(());
                }
                close_by = mailbox.close_by;
                let Some(frame) = mailbox.frames.pop_front() else { break };
                mailbox.bytes -= frame.len();
                drop(mailbox);
                flushed = self.write(frame).map_err(|e| self.explain(e))?;
            }
            if self.shared.lock().abandoned {
                return Ok(());
            }
            if flushed && close_by.is_some() && !closing {
                self.transport.begin_close()?;
                closing = true;
                flushed = self.transport.flush().unwrap_or(true);
            }

            let mut received = 0;
            while received < MAX_FRAMES_PER_ROUND {
                let Some(frame) = self.transport.receive()? else { break };
                self.handler.on_frame(&frame);
                received += 1;
            }
            let timeout = self.shared.lock().close_by.map(|by| by.saturating_duration_since(Instant::now()));
            if timeout.is_some_and(|t| t.is_zero()) {
                return Ok(());
            }
            if received == MAX_FRAMES_PER_ROUND {
                continue; // more may be buffered already; send in between
            }
            let interest = Event::new(0, true, !flushed);
            self.shared.poller.modify(self.transport.socket(), interest).map_err(failed)?;
            events.clear();
            self.shared.poller.wait(&mut events, timeout).map_err(failed)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::sync::mpsc::{channel, Sender};

    use super::*;
    use crate::sdk::transport::internal::tcp_transport::TcpTransport;

    /// Disconnects its channel when the I/O thread has ended.
    struct Alive(#[allow(dead_code)] Sender<()>);

    impl ConnectionHandler for Alive {
        fn on_frame(&self, _: &[u8]) {}
        fn on_lost(&self, _: NalixError) {}
    }

    #[test]
    fn a_released_connection_ends_although_the_peer_keeps_it() {
        let peer = TcpListener::bind("127.0.0.1:0").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let transport =
            TcpTransport::connect("127.0.0.1", peer.local_addr().unwrap().port(), deadline, 1 << 20).unwrap();
        let (alive, ended) = channel::<()>();
        let connection = Connection::start(Box::new(transport), Box::new(Alive(alive))).unwrap();
        let _kept = peer.accept().unwrap();
        connection.send(vec![0; 4 << 20]).unwrap(); // more than the socket takes
        connection.release(Duration::from_millis(50));
        let end = ended.recv_timeout(Duration::from_secs(5)).unwrap_err();
        assert_eq!(end, std::sync::mpsc::RecvTimeoutError::Disconnected);
    }
}
