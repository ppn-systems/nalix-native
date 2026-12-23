use std::time::Duration;

use super::session::{with, NalixSession};
use super::{bytes, guard, invalid, NalixPacket};
use crate::abstractions::networking::packets::Packet;
use crate::abstractions::status::StatusCode;
use crate::sdk::options::StreamOptions;
use crate::sdk::transport::PacketStream;

/// `nalix_stream_t`
pub struct NalixStream {
    packets: PacketStream,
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
            let inactivity_timeout =
                (inactivity_timeout_ms > 0).then(|| Duration::from_millis(inactivity_timeout_ms.into()));
            let options = StreamOptions { inactivity_timeout, ..Default::default() };
            // Only the caller can read the payloads, so it decides which packet is the last.
            let packets = s.stream_until(&Packet::new(opcode, bytes(payload, payload_len)?), &options, |_| false)?;
            out.write(Box::into_raw(Box::new(NalixStream { packets })));
            Ok(())
        })
    }
}

/// # Safety
/// `stream` must be a live stream that no other thread uses; `packet` must be writable.
#[no_mangle]
pub unsafe extern "C" fn nalix_stream_next(stream: *mut NalixStream, packet: *mut NalixPacket) -> i32 {
    guard(|| {
        let stream = unsafe { stream.as_mut() }.ok_or_else(|| invalid("stream is NULL"))?;
        if packet.is_null() {
            return Err(invalid("packet is NULL"));
        }
        unsafe { packet.write(NalixPacket::borrowed(&Packet::default())) };
        let next = stream.packets.next().unwrap_or_else(|| {
            Err(crate::NalixError::new(StatusCode::FailedPrecondition, "The stream has already failed"))
        })?;
        unsafe { packet.write(NalixPacket::owned(next)) };
        Ok(())
    })
}

/// # Safety
/// `stream` must be null or come from `nalix_session_stream`, and is gone afterwards.
#[no_mangle]
pub unsafe extern "C" fn nalix_stream_close(stream: *mut NalixStream) {
    if !stream.is_null() {
        guard(|| {
            drop(unsafe { Box::from_raw(stream) });
            Ok(())
        });
    }
}
