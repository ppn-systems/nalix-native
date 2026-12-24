use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::session::{with, NalixSession};
use super::{bytes, guard, invalid, limit, NalixPacket};
use crate::abstractions::networking::packets::Packet;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::sdk::options::StreamOptions;
use crate::sdk::transport::{no_packet, Route};

/// `NALIX_ANY_OPCODE`
const ANY_OPCODE: u32 = u32::MAX;

/// `nalix_stream_t`: the replies to one request, or a channel of pushed packets. One thread reads while others may cancel,
/// so it is only used through shared references.
pub struct NalixStream {
    route: Route,
    inactivity_timeout: Option<Duration>,
    ended: AtomicBool,
}

impl NalixStream {
    fn open(route: Route, inactivity_timeout: Option<Duration>) -> *mut Self {
        Box::into_raw(Box::new(Self { route, inactivity_timeout, ended: AtomicBool::new(false) }))
    }

    /// Only the inactivity timeout, given as None, ends the stream; it can be read again after `timeout`.
    fn read(&self, timeout: Option<Duration>) -> Result<Packet> {
        if self.ended.load(Ordering::Relaxed) {
            return Err(NalixError::new(StatusCode::FailedPrecondition, "The stream has already failed"));
        }
        let deadline = timeout.or(self.inactivity_timeout).and_then(|t| Instant::now().checked_add(t));
        let result = self.route.poll(deadline);
        if result.is_err() || (matches!(result, Ok(None)) && timeout.is_none()) {
            self.ended.store(true, Ordering::Relaxed);
        }
        result?.ok_or_else(no_packet)
    }
}

/// # Safety
/// As `nalix_session_send`; `out` must be writable.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_stream(
    session: *const NalixSession,
    opcode: u16,
    payload: *const u8,
    payload_len: usize,
    inactivity_timeout_ms: u32,
    out: *mut *mut NalixStream,
) -> i32 {
    unsafe {
        with(session, |s| {
            if out.is_null() {
                return Err(invalid("out is NULL"));
            }
            out.write(std::ptr::null_mut());
            // Only the caller can read the payloads, so it decides which packet is the last.
            let is_last = |_: &Packet| false;
            let request = Packet::new(opcode, bytes(payload, payload_len)?);
            let packets = s.stream_until(&request, &StreamOptions::default(), is_last)?;
            out.write(NalixStream::open(packets.into_route(), limit(inactivity_timeout_ms)));
            Ok(())
        })
    }
}

/// # Safety
/// `session` must be a live session and `out` writable.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_channel(
    session: *const NalixSession,
    opcode: u32,
    capacity: usize,
    out: *mut *mut NalixStream,
) -> i32 {
    unsafe {
        with(session, |s| {
            if out.is_null() {
                return Err(invalid("out is NULL"));
            }
            out.write(std::ptr::null_mut());
            let capacity = (capacity > 0).then_some(capacity);
            let channel = match opcode {
                ANY_OPCODE => s.channel::<Packet>(capacity),
                _ => s.channel_opcode(opcode.try_into().map_err(|_| invalid("opcode is out of range"))?, capacity),
            };
            out.write(NalixStream::open(channel.into_route(), None));
            Ok(())
        })
    }
}

/// # Safety
/// `stream` must be null or a live stream; `packet` must be null or writable.
unsafe fn read(stream: *const NalixStream, timeout: Option<Duration>, packet: *mut NalixPacket) -> i32 {
    guard(|| {
        let stream = unsafe { stream.as_ref() }.ok_or_else(|| invalid("stream is NULL"))?;
        if packet.is_null() {
            return Err(invalid("packet is NULL"));
        }
        unsafe { packet.write(NalixPacket::borrowed(&Packet::default())) };
        let next = stream.read(timeout)?;
        unsafe { packet.write(NalixPacket::owned(next)) };
        Ok(())
    })
}

/// # Safety
/// `stream` must be a live stream; `packet` must be writable.
#[no_mangle]
pub unsafe extern "C" fn nalix_stream_next(stream: *const NalixStream, packet: *mut NalixPacket) -> i32 {
    unsafe { read(stream, None, packet) }
}

/// # Safety
/// As `nalix_stream_next`.
#[no_mangle]
pub unsafe extern "C" fn nalix_stream_next_timeout(
    stream: *const NalixStream,
    timeout_ms: u32,
    packet: *mut NalixPacket,
) -> i32 {
    unsafe { read(stream, Some(Duration::from_millis(timeout_ms.into())), packet) }
}

/// # Safety
/// `stream` must be null or a live stream that is not closed before this returns.
#[no_mangle]
pub unsafe extern "C" fn nalix_stream_cancel(stream: *const NalixStream) {
    if let Some(stream) = unsafe { stream.as_ref() } {
        guard(|| {
            stream.route.cancel_handle().cancel();
            Ok(())
        });
    }
}

/// # Safety
/// `stream` must be null or come from `nalix_session_stream` or `nalix_session_channel`, and is gone afterwards.
#[no_mangle]
pub unsafe extern "C" fn nalix_stream_close(stream: *mut NalixStream) {
    if !stream.is_null() {
        guard(|| {
            drop(unsafe { Box::from_raw(stream) });
            Ok(())
        });
    }
}
