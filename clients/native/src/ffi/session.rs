use std::ffi::c_void;
use std::time::Duration;

use super::{bytes, config, guard, invalid, timeout_or, NalixConfig, NalixErrorInfo, NalixPacket};
use crate::abstractions::networking::packets::Packet;
use crate::abstractions::networking::protocols::ProtocolReason;
use crate::abstractions::security::CipherSuiteType;
use crate::abstractions::status::Result;
use crate::sdk::options::RequestOptions;
use crate::sdk::transport::Session;

const CONTROL_TIMEOUT: Duration = Duration::from_secs(5);

/// `nalix_session_t`
pub struct NalixSession {
    session: Session,
}

pub type PacketCallback = unsafe extern "C" fn(packet: *const NalixPacket, user_data: *mut c_void);
pub type StateCallback = unsafe extern "C" fn(state: i32, user_data: *mut c_void);
pub type ErrorCallback = unsafe extern "C" fn(error: *const NalixErrorInfo, user_data: *mut c_void);
pub type ReadyCallback = unsafe extern "C" fn(user_data: *mut c_void);

/// The caller's context pointer. The header requires it to be usable from the callback thread.
#[derive(Clone, Copy)]
struct UserData(*mut c_void);
unsafe impl Send for UserData {}
unsafe impl Sync for UserData {}

impl UserData {
    fn get(self) -> *mut c_void {
        self.0
    }
}

/// Runs `call` with the session behind `handle`.
pub(super) unsafe fn with(handle: *const NalixSession, call: impl FnOnce(&Session) -> Result<()>) -> i32 {
    guard(|| match unsafe { handle.as_ref() } {
        Some(handle) => call(&handle.session),
        None => Err(invalid("session is NULL")),
    })
}

unsafe fn store<T>(out: *mut T, value: T) {
    if !out.is_null() {
        unsafe { out.write(value) };
    }
}

/// # Safety
/// `config` must come from `nalix_config_init`; `out` must be writable.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_create(config: *const NalixConfig, out: *mut *mut NalixSession) -> i32 {
    guard(|| {
        if out.is_null() {
            return Err(invalid("out is NULL"));
        }
        unsafe { out.write(std::ptr::null_mut()) };
        let config = unsafe { config.as_ref() }.ok_or_else(|| invalid("config is NULL"))?;
        let session = Session::new(unsafe { config::to_options(config) }?)?;
        unsafe { out.write(Box::into_raw(Box::new(NalixSession { session }))) };
        Ok(())
    })
}

/// Disconnects and frees the session. No callback runs once this returns.
///
/// # Safety
/// `session` must be null or come from `nalix_session_create`, and no other call may use it any more.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_destroy(session: *mut NalixSession) {
    if !session.is_null() {
        guard(|| {
            unsafe { Box::from_raw(session) }.session.shut_down();
            Ok(())
        });
    }
}

/// # Safety
/// `session` must be a live session.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_connect(session: *const NalixSession) -> i32 {
    unsafe { with(session, Session::connect) }
}

/// # Safety
/// `session` must be a live session; `resumed` null or writable.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_connect_with_resume(session: *const NalixSession, resumed: *mut bool) -> i32 {
    unsafe { with(session, |s| s.connect_with_resume().map(|outcome| store(resumed, outcome.resumed))) }
}

/// # Safety
/// `session` must be a live session; `server_public_key` null or 32 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_handshake(session: *const NalixSession, server_public_key: *mut u8) -> i32 {
    unsafe { with(session, |s| s.handshake().map(|r| store(server_public_key.cast(), r.server_public_key))) }
}

/// # Safety
/// `session` must be a live session.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_wait_until_ready(session: *const NalixSession, timeout_ms: u32) -> i32 {
    unsafe { with(session, |s| s.wait_until_ready((timeout_ms > 0).then(|| Duration::from_millis(timeout_ms.into())))) }
}

/// # Safety
/// `session` must be a live session.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_disconnect(session: *const NalixSession) -> i32 {
    unsafe {
        with(session, |s| {
            s.disconnect_gracefully(ProtocolReason::NONE);
            Ok(())
        })
    }
}

/// # Safety
/// `session` must be null or a live session.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_state(session: *const NalixSession) -> i32 {
    unsafe { session.as_ref() }.map_or(0, |s| s.session.connectivity() as i32)
}

/// # Safety
/// `session` must be null or a live session.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_is_encrypted(session: *const NalixSession) -> bool {
    unsafe { session.as_ref() }.is_some_and(|s| s.session.state().is_encrypted())
}

/// # Safety
/// `session` must be null or a live session; `out` null or 32 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_trusted_server_key(session: *const NalixSession, out: *mut u8) -> bool {
    let key = unsafe { session.as_ref() }.and_then(|s| s.session.state().trusted_server_key().copied());
    if let Some(key) = key {
        unsafe { store(out.cast(), key) };
    }
    key.is_some()
}

/// # Safety
/// `session` must be a live session, `payload` readable for `payload_len` bytes, `sequence_id` null or writable.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_send(
    session: *const NalixSession,
    opcode: u16,
    payload: *const u8,
    payload_len: usize,
    sequence_id: *mut u16,
) -> i32 {
    unsafe {
        with(session, |s| {
            let id = s.send(&Packet::new(opcode, bytes(payload, payload_len)?))?;
            store(sequence_id, id);
            Ok(())
        })
    }
}

/// # Safety
/// As `nalix_session_send`; `reply` must be null or writable.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_request(
    session: *const NalixSession,
    opcode: u16,
    payload: *const u8,
    payload_len: usize,
    timeout_ms: u32,
    reply: *mut NalixPacket,
) -> i32 {
    unsafe {
        with(session, |s| {
            if !reply.is_null() {
                reply.write(NalixPacket::borrowed(&Packet::default()));
            }
            let timeout = (timeout_ms > 0).then(|| Duration::from_millis(timeout_ms.into()));
            let options = RequestOptions { timeout, ..Default::default() };
            let answer = s.request_with(&Packet::new(opcode, bytes(payload, payload_len)?), &options)?;
            if !reply.is_null() {
                reply.write(NalixPacket::owned(answer));
            }
            Ok(())
        })
    }
}

/// # Safety
/// `session` must be a live session; `round_trip_us` null or writable.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_ping(
    session: *const NalixSession,
    timeout_ms: u32,
    round_trip_us: *mut u64,
) -> i32 {
    unsafe {
        with(session, |s| {
            s.ping(timeout_or(timeout_ms, CONTROL_TIMEOUT)).map(|rtt| store(round_trip_us, rtt.as_micros() as u64))
        })
    }
}

/// # Safety
/// `session` must be a live session; `offset_ms` null or writable.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_sync_time(
    session: *const NalixSession,
    timeout_ms: u32,
    offset_ms: *mut f64,
) -> i32 {
    unsafe {
        with(session, |s| {
            s.sync_time(timeout_or(timeout_ms, CONTROL_TIMEOUT)).map(|result| store(offset_ms, result.offset_ms))
        })
    }
}

/// # Safety
/// `session` must be a live session.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_rekey(session: *const NalixSession, timeout_ms: u32) -> i32 {
    unsafe { with(session, |s| s.rekey(timeout_or(timeout_ms, CONTROL_TIMEOUT))) }
}

/// # Safety
/// `session` must be a live session.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_update_cipher(session: *const NalixSession, suite: u8, timeout_ms: u32) -> i32 {
    unsafe { with(session, |s| s.update_cipher(CipherSuiteType(suite), timeout_or(timeout_ms, CONTROL_TIMEOUT))) }
}

/// # Safety
/// `session` must be a live session; `callback` and `user_data` must stay valid until it is destroyed.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_on_packet(
    session: *const NalixSession,
    callback: Option<PacketCallback>,
    user_data: *mut c_void,
) -> i32 {
    let data = UserData(user_data);
    unsafe {
        with(session, |s| {
            let callback = callback.ok_or_else(|| invalid("callback is NULL"))?;
            s.on_packet(move |packet| callback(&NalixPacket::borrowed(packet), data.get())).detach();
            Ok(())
        })
    }
}

/// # Safety
/// As `nalix_session_on_packet`.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_on_state(
    session: *const NalixSession,
    callback: Option<StateCallback>,
    user_data: *mut c_void,
) -> i32 {
    let data = UserData(user_data);
    unsafe {
        with(session, |s| {
            let callback = callback.ok_or_else(|| invalid("callback is NULL"))?;
            s.on_state_change(move |state| callback(state as i32, data.get())).detach();
            Ok(())
        })
    }
}

/// # Safety
/// As `nalix_session_on_packet`.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_on_disconnected(
    session: *const NalixSession,
    callback: Option<ErrorCallback>,
    user_data: *mut c_void,
) -> i32 {
    let data = UserData(user_data);
    unsafe {
        with(session, |s| {
            let callback = callback.ok_or_else(|| invalid("callback is NULL"))?;
            s.on_disconnected(move |error| callback(&NalixErrorInfo::from(error), data.get())).detach();
            Ok(())
        })
    }
}

/// # Safety
/// As `nalix_session_on_packet`.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_on_error(
    session: *const NalixSession,
    callback: Option<ErrorCallback>,
    user_data: *mut c_void,
) -> i32 {
    let data = UserData(user_data);
    unsafe {
        with(session, |s| {
            let callback = callback.ok_or_else(|| invalid("callback is NULL"))?;
            s.on_error(move |error| callback(&NalixErrorInfo::from(error), data.get())).detach();
            Ok(())
        })
    }
}

/// # Safety
/// As `nalix_session_on_packet`.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_on_ready(
    session: *const NalixSession,
    callback: Option<ReadyCallback>,
    user_data: *mut c_void,
) -> i32 {
    let data = UserData(user_data);
    unsafe {
        with(session, |s| {
            let callback = callback.ok_or_else(|| invalid("callback is NULL"))?;
            s.on_ready(move || callback(data.get())).detach();
            Ok(())
        })
    }
}
