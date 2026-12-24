use std::cell::RefCell;
use std::ffi::c_char;

use crate::abstractions::status::{NalixError, StatusCode};

const MESSAGE_SIZE: usize = 256;

/// `nalix_error_t`
#[repr(C)]
pub struct NalixErrorInfo {
    pub code: i32,
    pub reason: u16,
    pub credit: u16,
    pub retry_after_ms: u32,
    pub close_code: u16,
    pub advice: u8,
    pub transient: bool,
    pub message: [c_char; MESSAGE_SIZE],
}

impl From<&NalixError> for NalixErrorInfo {
    fn from(error: &NalixError) -> Self {
        let d = &error.details;
        let mut message = [0; MESSAGE_SIZE];
        let mut end = error.message.len().min(MESSAGE_SIZE - 1);
        while !error.message.is_char_boundary(end) {
            end -= 1;
        }
        for (to, from) in message.iter_mut().zip(&error.message.as_bytes()[..end]) {
            *to = *from as c_char;
        }
        Self {
            code: error.code as i32,
            reason: d.reason.0,
            credit: d.credit,
            retry_after_ms: d.retry_after_ms,
            close_code: d.close_code.unwrap_or(0),
            advice: d.advice.map_or(0, |a| a.0),
            transient: d.transient,
            message,
        }
    }
}

thread_local! {
    static LAST: RefCell<Option<NalixError>> = const { RefCell::new(None) };
}

pub(super) fn set_last(error: NalixError) {
    LAST.with(|last| *last.borrow_mut() = Some(error));
}

/// The error behind `code`, if the last failed call on this thread returned that.
pub(super) fn last(code: i32) -> Option<NalixError> {
    LAST.with(|last| last.borrow().clone()).filter(|error| error.code as i32 == code)
}

/// Details of the last failed call on this thread. Code 0 when none has failed.
///
/// # Safety
/// `out` must be null or point to a writable `nalix_error_t`.
#[no_mangle]
pub unsafe extern "C" fn nalix_last_error(out: *mut NalixErrorInfo) {
    if !out.is_null() {
        let info = LAST.with(|last| match &*last.borrow() {
            Some(error) => NalixErrorInfo::from(error),
            None => NalixErrorInfo::from(&NalixError::new(StatusCode::Ok, "")),
        });
        unsafe { out.write(info) };
    }
}

/// The name of a status code, such as "UNAVAILABLE".
#[no_mangle]
pub extern "C" fn nalix_status_name(code: i32) -> *const c_char {
    match code {
        0 => c"OK",
        1 => c"CANCELLED",
        3 => c"INVALID_ARGUMENT",
        4 => c"DEADLINE_EXCEEDED",
        5 => c"NOT_FOUND",
        6 => c"ALREADY_EXISTS",
        7 => c"PERMISSION_DENIED",
        8 => c"RESOURCE_EXHAUSTED",
        9 => c"FAILED_PRECONDITION",
        10 => c"ABORTED",
        11 => c"OUT_OF_RANGE",
        12 => c"UNIMPLEMENTED",
        13 => c"INTERNAL",
        14 => c"UNAVAILABLE",
        15 => c"DATA_LOSS",
        16 => c"UNAUTHENTICATED",
        _ => c"UNKNOWN",
    }
    .as_ptr()
}
