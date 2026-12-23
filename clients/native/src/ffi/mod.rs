//! The C ABI, declared in `include/nalix.h`. This layer only translates: types, strings, callbacks and errors.
//!
//! Rules it keeps: no panic crosses the boundary, null handles are INVALID_ARGUMENT, and memory is freed by the side
//! that allocated it.

mod config;
mod error;
mod packet;
mod session;
mod stream;

pub use config::*;
pub use error::*;
pub use packet::*;
pub use session::*;
pub use stream::*;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

use crate::abstractions::status::{NalixError, Result, StatusCode};

/// Runs `call`, records its error for `nalix_last_error` and returns the status code.
fn guard(call: impl FnOnce() -> Result<()>) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(call))
        .unwrap_or_else(|_| Err(NalixError::new(StatusCode::Internal, "Internal error (panic)")));
    match result {
        Ok(()) => StatusCode::Ok as i32,
        Err(error) => {
            let code = error.code as i32;
            error::set_last(error);
            code
        }
    }
}

fn invalid(what: &str) -> NalixError {
    NalixError::new(StatusCode::InvalidArgument, what)
}

/// 0 stands for the default, as in all durations of the C ABI.
fn timeout_or(ms: u32, default: Duration) -> Duration {
    if ms == 0 {
        default
    } else {
        Duration::from_millis(ms.into())
    }
}

/// Views `length` bytes at `data`; null is allowed when `length` is 0.
///
/// # Safety
/// `data` must point to `length` readable bytes.
unsafe fn bytes<'a>(data: *const u8, length: usize) -> Result<&'a [u8]> {
    match (data.is_null(), length) {
        (_, 0) => Ok(&[]),
        (true, _) => Err(invalid("payload is NULL")),
        (false, _) => Ok(unsafe { std::slice::from_raw_parts(data, length) }),
    }
}

/// The Nalix release whose protocol this library implements, such as "14.4.5".
#[no_mangle]
pub extern "C" fn nalix_target_version() -> *const std::ffi::c_char {
    c"14.4.5".as_ptr()
}

/// The version of this library.
#[no_mangle]
pub extern "C" fn nalix_version() -> *const std::ffi::c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast()
}
