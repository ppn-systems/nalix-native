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
/// Bytes that are taken from the queue for one write. Many small frames leave in one system call and, for TLS, in one
/// record.
const MAX_BATCH_BYTES: usize = 64 * 1024;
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
    /// Why another thread than the I/O thread failed to write.
    write_error: Option<NalixError>,
}

struct Io {
    transport: Box<dyn FrameTransport>,
    /// Empty between two writes; kept for its memory.
    batch: Vec<Vec<u8>>,
}

struct Shared {
    mailbox: Mutex<Mailbox>,
    finished: Condvar,
    poller: Poller,
    /// Held by the I/O thread except while it waits for events. Others only try to lock it.
    io: Mutex<Io>,
}

/// What became of the queued frames.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Progress {
    Done,
    /// There is more to write.
    More,
    /// The socket cannot take more now.
    Blocked,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Mailbox> {
        self.mailbox.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lock_io(&self) -> MutexGuard<'_, Io> {
        self.io.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wake(&self) {
        let _ = self.poller.notify();
    }

    /// Writes one batch of the queued frames.
    fn write(&self, io: &mut Io) -> Result<Progress> {
        // Take new frames only when the previous ones are written, so that the queue limit means something.
        if !io.transport.flush()? {
            return Ok(Progress::Blocked);
        }
        let more = self.lock().take_batch(&mut io.batch);
        if io.batch.is_empty() {
            return Ok(Progress::Done);
        }
        for frame in io.batch.drain(..) {
            io.transport.queue(frame)?;
        }
        Ok(match io.transport.flush()? {
            false => Progress::Blocked,
            true if more => Progress::More,
            true => Progress::Done,
        })
    }
}

impl Mailbox {
    /// Moves frames to `batch`. Returns whether some are left.
    fn take_batch(&mut self, batch: &mut Vec<Vec<u8>>) -> bool {
        let mut size = 0;
        while size < MAX_BATCH_BYTES {
            let Some(frame) = self.frames.pop_front() else { return false };
            size += frame.len();
            self.bytes -= frame.len();
            batch.push(frame);
        }
        !self.frames.is_empty()
    }
}

/// A frame that is queued but that nobody writes yet: call one of the methods, without holding locks.
#[must_use = "the frame would wait for the next one"]
pub struct Queued(Arc<Shared>);

impl Queued {
    /// Leaves the frame to the I/O thread, which writes all that has gathered by then at once.
    pub fn hand_over(self) {
        self.0.wake();
    }

    /// Writes the frame on this thread, unless the I/O thread is at work. For a caller that would only wait meanwhile:
    /// it saves waking a thread.
    pub fn write_now(self) {
        let written = match self.0.io.try_lock() {
            Ok(mut io) => match self.0.write(&mut io) {
                Ok(_) if io.transport.has_received() => Ok(Progress::More), // the I/O thread delivers it
                written => written,
            },
            Err(_) => Ok(Progress::More),
        };
        match written {
            Ok(Progress::Done) => return,
            Ok(_) => {}
            Err(error) => self.0.lock().write_error = Some(error),
        }
        self.0.wake();
    }
}

/// One open transport and the thread that drives it. A reconnect makes a new one.
pub struct Connection {
    shared: Arc<Shared>,
}

impl Connection {
    pub fn start(transport: Box<dyn FrameTransport>, handler: Box<dyn ConnectionHandler>) -> Result<Self> {
        let poller = Poller::new().map_err(|e| NalixError::new(StatusCode::Internal, format!("Cannot poll: {e}")))?;
        let io = Mutex::new(Io { transport, batch: Vec::new() });
        let shared = Arc::new(Shared { mailbox: Mutex::default(), finished: Condvar::new(), poller, io });
        let io_loop = IoLoop { shared: shared.clone(), handler };
        spawn("nalix-io", move || io_loop.run())?;
        Ok(Self { shared })
    }

    /// Queues a frame. Frames leave in the order of the calls.
    pub fn send(&self, frame: Vec<u8>) -> Result<Queued> {
        let mut mailbox = self.shared.lock();
        if mailbox.finished || mailbox.close_by.is_some() {
            return Err(NalixError::new(StatusCode::Unavailable, "The connection is closed"));
        }
        if mailbox.bytes + frame.len() > MAX_QUEUED_BYTES {
            return Err(NalixError::new(StatusCode::ResourceExhausted, "The send queue is full"));
        }
        mailbox.bytes += frame.len();
        mailbox.frames.push_back(frame);
        Ok(Queued(self.shared.clone()))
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
    handler: Box<dyn ConnectionHandler>,
}

impl IoLoop {
    fn run(self) {
        let end = self.drive();
        let _ = self.shared.lock_io().transport.socket().shutdown(Shutdown::Both);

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
    fn drive(&self) -> Result<()> {
        let poller = &self.shared.poller;
        // SAFETY: the socket is removed from the poller below, and both belong to `shared`.
        unsafe { poller.add(self.shared.lock_io().transport.socket(), Event::readable(0)) }.map_err(polling_failed)?;
        let end = self.pump();
        let _ = poller.delete(self.shared.lock_io().transport.socket());
        end
    }

    /// Writing failed. The peer may have said why just before: deliver what still arrives and prefer its reason.
    fn explain(&self, io: &mut Io, write_error: NalixError) -> NalixError {
        loop {
            match io.transport.receive() {
                Ok(Some(frame)) => self.handler.on_frame(&frame),
                Ok(None) => return write_error,
                Err(reason) => return reason,
            }
        }
    }

    fn pump(&self) -> Result<()> {
        let mut events = Events::new();
        let mut closing = false;
        loop {
            let mut io = self.shared.lock_io();
            let failed_elsewhere = {
                let mut mailbox = self.shared.lock();
                if mailbox.abandoned {
                    return Ok(());
                }
                mailbox.write_error.take()
            };
            let written = failed_elsewhere.map_or_else(|| self.shared.write(&mut io), Err);
            let mut progress = written.map_err(|e| self.explain(&mut io, e))?;
            let close_by = {
                let mailbox = self.shared.lock();
                // What came after the write above must leave before the closing handshake.
                if progress == Progress::Done && !mailbox.frames.is_empty() {
                    progress = Progress::More;
                }
                mailbox.close_by
            };
            if progress == Progress::Done && close_by.is_some() && !closing {
                io.transport.begin_close()?;
                closing = true;
                if !io.transport.flush().unwrap_or(true) {
                    progress = Progress::Blocked;
                }
            }

            let mut received = 0;
            while received < MAX_FRAMES_PER_ROUND {
                let Some(frame) = io.transport.receive()? else { break };
                self.handler.on_frame(&frame);
                received += 1;
            }
            let timeout = close_by.map(|by| by.saturating_duration_since(Instant::now()));
            if timeout.is_some_and(|t| t.is_zero()) {
                return Ok(());
            }
            if received == MAX_FRAMES_PER_ROUND || progress == Progress::More {
                continue; // more may be buffered already
            }
            let interest = Event::new(0, true, progress == Progress::Blocked);
            self.shared.poller.modify(io.transport.socket(), interest).map_err(polling_failed)?;
            drop(io);
            events.clear();
            self.shared.poller.wait(&mut events, timeout).map_err(polling_failed)?;
        }
    }
}

fn polling_failed(error: std::io::Error) -> NalixError {
    NalixError::new(StatusCode::Internal, format!("Polling failed: {error}"))
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::thread::ThreadId;

    use super::*;
    use crate::sdk::transport::internal::tcp_transport::TcpTransport;

    /// Disconnects its channel when the I/O thread has ended.
    struct Alive(#[allow(dead_code)] Sender<()>);

    impl ConnectionHandler for Alive {
        fn on_frame(&self, _: &[u8]) {}
        fn on_lost(&self, _: NalixError) {}
    }

    /// Puts frames on a socket as they are and records which thread does so, and how often it flushes something. Each
    /// time it also receives what it sends.
    struct Recorder {
        socket: TcpStream,
        queued: Vec<u8>,
        received: Option<Vec<u8>>,
        reading: Sender<()>,
        writers: Arc<Mutex<Vec<ThreadId>>>,
        broken: bool,
    }

    impl FrameTransport for Recorder {
        fn socket(&self) -> &TcpStream {
            &self.socket
        }

        fn queue(&mut self, frame: Vec<u8>) -> Result<()> {
            self.queued.extend(frame);
            Ok(())
        }

        fn flush(&mut self) -> Result<bool> {
            if !self.queued.is_empty() {
                self.writers.lock().unwrap().push(std::thread::current().id());
                if self.broken {
                    return Err(NalixError::new(StatusCode::Unavailable, "broken"));
                }
                let sent = std::mem::take(&mut self.queued);
                self.socket.write_all(&sent).unwrap();
                self.received = Some(sent);
            }
            Ok(true)
        }

        fn receive(&mut self) -> Result<Option<Vec<u8>>> {
            let _ = self.reading.send(());
            Ok(self.received.take())
        }

        fn has_received(&self) -> bool {
            self.received.is_some()
        }

        fn begin_close(&mut self) -> Result<()> {
            Ok(())
        }
    }

    struct Heard(Sender<Result<Vec<u8>>>);

    impl ConnectionHandler for Heard {
        fn on_frame(&self, frame: &[u8]) {
            let _ = self.0.send(Ok(frame.to_vec()));
        }
        fn on_lost(&self, error: NalixError) {
            let _ = self.0.send(Err(error));
        }
    }

    struct Recorded {
        connection: Connection,
        peer: TcpStream,
        writers: Arc<Mutex<Vec<ThreadId>>>,
        heard: Receiver<Result<Vec<u8>>>,
    }

    fn recorded(broken: bool) -> Recorded {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let writers = Arc::<Mutex<Vec<_>>>::default();
        let (reading, read) = channel();
        let transport =
            Recorder { socket, queued: Vec::new(), received: None, reading, writers: writers.clone(), broken };
        let (sender, heard) = channel();
        let connection = Connection::start(Box::new(transport), Box::new(Heard(sender))).unwrap();
        read.recv_timeout(Duration::from_secs(5)).unwrap();
        drop(connection.shared.lock_io()); // which the I/O thread lets go of only to wait for events
        Recorded { connection, peer: listener.accept().unwrap().0, writers, heard }
    }

    #[test]
    fn small_frames_leave_together_and_in_order() {
        let r = recorded(false);
        let frames: Vec<_> = (0..1000u16).map(|i| r.connection.send(i.to_le_bytes().to_vec()).unwrap()).collect();
        frames.into_iter().for_each(Queued::hand_over);
        let mut arrived = [0; 2000];
        r.peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        r.peer.try_clone().unwrap().read_exact(&mut arrived).unwrap();
        assert!(arrived.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).eq(0..1000));
        let writers = r.writers.lock().unwrap();
        assert_eq!(writers.len(), 1, "one system call for all");
        assert_ne!(writers[0], std::thread::current().id());
    }

    #[test]
    fn a_waiting_caller_writes_its_frame_itself() {
        let r = recorded(false);
        r.connection.send(vec![7]).unwrap().write_now();
        assert_eq!(*r.writers.lock().unwrap(), [std::thread::current().id()]);
        // What came in with it is delivered although the socket has nothing to read.
        assert_eq!(r.heard.recv_timeout(Duration::from_secs(5)).unwrap().unwrap(), [7]);
    }

    #[test]
    fn a_caller_that_cannot_write_ends_the_connection() {
        let r = recorded(true);
        r.connection.send(vec![7]).unwrap().write_now();
        assert_eq!(r.heard.recv_timeout(Duration::from_secs(5)).unwrap().unwrap_err().message, "broken");
        assert!(r.connection.send(vec![8]).is_err());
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
        connection.send(vec![0; 4 << 20]).unwrap().hand_over(); // more than the socket takes
        connection.release(Duration::from_millis(50));
        let end = ended.recv_timeout(Duration::from_secs(5)).unwrap_err();
        assert_eq!(end, std::sync::mpsc::RecvTimeoutError::Disconnected);
    }
}
