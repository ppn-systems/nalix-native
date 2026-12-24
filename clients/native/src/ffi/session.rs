use std::ffi::c_void;
use std::mem::offset_of;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::ThreadId;
use std::time::Duration;

use super::{bytes, config, error, guard, invalid, limit, read_sized, timeout_or};
use super::{NalixConfig, NalixErrorInfo, NalixPacket};
use crate::abstractions::networking::packets::Packet;
use crate::abstractions::networking::protocols::ProtocolReason;
use crate::abstractions::security::CipherSuiteType;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::sdk::options::RequestOptions;
use crate::sdk::transport::{CancelToken, Session};

const CONTROL_TIMEOUT: Duration = Duration::from_secs(5);

/// `nalix_session_t`
pub struct NalixSession {
    session: Session,
    hooks: Arc<Hooks>,
}

pub type PacketCallback = unsafe extern "C" fn(packet: *const NalixPacket, user_data: *mut c_void);
pub type StateCallback = unsafe extern "C" fn(state: i32, user_data: *mut c_void);
pub type ErrorCallback = unsafe extern "C" fn(error: *const NalixErrorInfo, user_data: *mut c_void);
pub type ReadyCallback = unsafe extern "C" fn(user_data: *mut c_void);
pub type ReconnectCallback = unsafe extern "C" fn(session: *const NalixSession, user_data: *mut c_void) -> i32;

/// `nalix_request_options_t`. New members go to the end.
#[repr(C)]
pub struct NalixRequestOptions {
    pub struct_size: usize,
    pub timeout_ms: u32,
    pub retry_count: u32,
    pub retry_delay_ms: u32,
    pub max_retry_after_ms: u32,
    pub deadline_ms: u32,
    pub encrypt: i32,
    pub retry_on_rejection: bool,
    pub cancel: *const NalixCancelToken,
}

impl Default for NalixRequestOptions {
    fn default() -> Self {
        Self {
            struct_size: 0,
            timeout_ms: 0,
            retry_count: 0,
            retry_delay_ms: 0,
            max_retry_after_ms: 0,
            deadline_ms: 0,
            encrypt: 0,
            retry_on_rejection: false,
            cancel: std::ptr::null(),
        }
    }
}

/// `nalix_cancel_token_t`
pub struct NalixCancelToken(CancelToken);

/// Size of the struct without `cancel`, the first member that is optional.
const REQUEST_OPTIONS_V1_SIZE: usize =
    (offset_of!(NalixRequestOptions, retry_on_rejection) + 1).next_multiple_of(align_of::<NalixRequestOptions>());

/// # Safety
/// `options` must be null or point to a `nalix_request_options_t` of the size it says.
unsafe fn request_options(options: *const NalixRequestOptions) -> Result<(RequestOptions, Option<CancelToken>)> {
    if options.is_null() {
        return Ok((RequestOptions::default(), None));
    }
    let o = unsafe { read_sized(options, REQUEST_OPTIONS_V1_SIZE, NalixRequestOptions::default(), "options") }?;
    let defaults = RequestOptions::default();
    let cancel = unsafe { o.cancel.as_ref() }.map(|token| token.0.clone());
    let options = RequestOptions {
        timeout: limit(o.timeout_ms),
        retry_count: o.retry_count,
        retry_delay: Duration::from_millis(o.retry_delay_ms.into()),
        retry_on_rejection: o.retry_on_rejection,
        max_retry_after: timeout_or(o.max_retry_after_ms, defaults.max_retry_after),
        deadline: limit(o.deadline_ms),
        encrypt: encryption(o.encrypt)?,
    };
    Ok((options, cancel))
}

/// # Safety
/// `out` must be null or writable.
#[no_mangle]
pub unsafe extern "C" fn nalix_cancel_token_create(out: *mut *mut NalixCancelToken) -> i32 {
    guard(|| {
        if out.is_null() {
            return Err(invalid("out is NULL"));
        }
        unsafe { out.write(Box::into_raw(Box::new(NalixCancelToken(CancelToken::new())))) };
        Ok(())
    })
}

/// # Safety
/// `token` must be null or a live token that is not destroyed before this returns.
#[no_mangle]
pub unsafe extern "C" fn nalix_cancel_token_cancel(token: *const NalixCancelToken) {
    if let Some(token) = unsafe { token.as_ref() } {
        guard(|| {
            token.0.cancel();
            Ok(())
        });
    }
}

/// # Safety
/// `token` must be null or come from `nalix_cancel_token_create`, and is gone afterwards.
#[no_mangle]
pub unsafe extern "C" fn nalix_cancel_token_destroy(token: *mut NalixCancelToken) {
    if !token.is_null() {
        guard(|| {
            drop(unsafe { Box::from_raw(token) });
            Ok(())
        });
    }
}

/// `nalix_encrypt`
fn encryption(choice: i32) -> Result<Option<bool>> {
    match choice {
        0 => Ok(None),
        1 => Ok(Some(true)),
        2 => Ok(Some(false)),
        _ => Err(invalid("encrypt is not a nalix_encrypt value")),
    }
}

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

/// The callbacks of an automatic reconnect. They run on its thread, which may outlive the session handle.
#[derive(Default)]
struct Hooks {
    state: Mutex<HookState>,
    finished: Condvar,
}

#[derive(Default)]
struct HookState {
    resumed: Option<Hook>,
    reauthenticate: Option<Hook>,
    /// One entry per callback that runs. There are several when one is still busy after a disconnect.
    running: Vec<ThreadId>,
}

#[derive(Clone, Copy)]
struct Hook {
    callback: ReconnectCallback,
    session: *const NalixSession,
    user_data: UserData,
}
// SAFETY: `Hooks::clear` waits for the callback before the session is freed; for `user_data` see there.
unsafe impl Send for Hook {}

impl Hooks {
    fn lock(&self) -> MutexGuard<'_, HookState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn run(&self, pick: fn(&HookState) -> Option<Hook>) -> Result<()> {
        let thread = std::thread::current().id();
        let hook = {
            let mut state = self.lock();
            let Some(hook) = pick(&state) else { return Ok(()) };
            state.running.push(thread);
            hook
        };
        let status = unsafe { (hook.callback)(hook.session, hook.user_data.get()) };
        self.lock().running.retain(|t| *t != thread);
        self.finished.notify_all();
        if status == StatusCode::Ok as i32 {
            return Ok(());
        }
        Err(error::last(status).unwrap_or_else(|| {
            NalixError::new(StatusCode::Aborted, format!("The reconnect callback returned {status}"))
        }))
    }

    /// Removes the callbacks and waits until none is running, except on the calling thread.
    fn clear(&self) {
        let thread = std::thread::current().id();
        let mut state = self.lock();
        (state.resumed, state.reauthenticate) = (None, None);
        while state.running.iter().any(|t| *t != thread) {
            state = self.finished.wait(state).unwrap_or_else(|e| e.into_inner());
        }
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
        let mut options = unsafe { config::to_options(config) }?;
        let hooks = Arc::new(Hooks::default());
        let (resumed, reauthenticate) = (hooks.clone(), hooks.clone());
        options.on_resumed = Some(Arc::new(move |_| resumed.run(|h| h.resumed)));
        options.on_reauthenticate = Some(Arc::new(move |_| reauthenticate.run(|h| h.reauthenticate)));
        let session = Session::new(options)?;
        unsafe { out.write(Box::into_raw(Box::new(NalixSession { session, hooks }))) };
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
            let handle = unsafe { &*session };
            handle.session.disconnect(); // cancels what a reconnect callback waits for
            handle.hooks.clear();
            handle.session.shut_down();
            drop(unsafe { Box::from_raw(session) });
            Ok(())
        });
    }
}

/// # Safety
/// `session` must be a live session, `certificate` readable for `size` bytes.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_add_root_certificate(
    session: *const NalixSession,
    certificate: *const u8,
    size: usize,
) -> i32 {
    unsafe { with(session, |s| s.add_root_certificate(bytes(certificate, size)?.to_vec())) }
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
    unsafe { with(session, |s| s.wait_until_ready(limit(timeout_ms))) }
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
/// As `nalix_session_send`; `sent_sequence_id` null or writable.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_send_with(
    session: *const NalixSession,
    opcode: u16,
    payload: *const u8,
    payload_len: usize,
    sequence_id: u16,
    encrypt: i32,
    sent_sequence_id: *mut u16,
) -> i32 {
    unsafe {
        with(session, |s| {
            let packet = Packet::new(opcode, bytes(payload, payload_len)?).with_sequence_id(sequence_id);
            let id = s.transmit(&packet, encryption(encrypt)?)?;
            store(sent_sequence_id, id);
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
    let options =
        NalixRequestOptions { struct_size: size_of::<NalixRequestOptions>(), timeout_ms, ..Default::default() };
    unsafe { nalix_session_request_with(session, opcode, payload, payload_len, &options, reply) }
}

/// # Safety
/// As `nalix_session_request`; `options` must be null or point to a `nalix_request_options_t` of the size it says, whose
/// `cancel` is null or a live token.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_request_with(
    session: *const NalixSession,
    opcode: u16,
    payload: *const u8,
    payload_len: usize,
    options: *const NalixRequestOptions,
    reply: *mut NalixPacket,
) -> i32 {
    unsafe {
        with(session, |s| {
            if !reply.is_null() {
                reply.write(NalixPacket::borrowed(&Packet::default()));
            }
            let (options, cancel) = request_options(options)?;
            let request = Packet::new(opcode, bytes(payload, payload_len)?);
            let answer = match cancel {
                Some(token) => s.with_cancel(&token).request_with(&request, &options),
                None => s.request_with(&request, &options),
            }?;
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

/// # Safety
/// As `nalix_session_on_packet`; a null `callback` removes the present one.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_on_resumed(
    session: *const NalixSession,
    callback: Option<ReconnectCallback>,
    user_data: *mut c_void,
) -> i32 {
    unsafe { set_hook(session, callback, user_data, |state| &mut state.resumed) }
}

/// # Safety
/// As `nalix_session_on_resumed`.
#[no_mangle]
pub unsafe extern "C" fn nalix_session_on_reauthenticate(
    session: *const NalixSession,
    callback: Option<ReconnectCallback>,
    user_data: *mut c_void,
) -> i32 {
    unsafe { set_hook(session, callback, user_data, |state| &mut state.reauthenticate) }
}

unsafe fn set_hook(
    session: *const NalixSession,
    callback: Option<ReconnectCallback>,
    user_data: *mut c_void,
    slot: fn(&mut HookState) -> &mut Option<Hook>,
) -> i32 {
    guard(|| {
        let handle = unsafe { session.as_ref() }.ok_or_else(|| invalid("session is NULL"))?;
        let user_data = UserData(user_data);
        *slot(&mut handle.hooks.lock()) = callback.map(|callback| Hook { callback, session, user_data });
        Ok(())
    })
}
