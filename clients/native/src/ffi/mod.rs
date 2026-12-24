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

/// 0 stands for no limit.
fn limit(ms: u32) -> Option<Duration> {
    (ms > 0).then(|| Duration::from_millis(ms.into()))
}

/// Reads a struct that begins with its size as the caller knows it. Members the caller does not have keep `defaults`.
///
/// # Safety
/// `source` must be null or point to as many readable bytes as its first member, a `size_t`, says.
unsafe fn read_sized<T>(source: *const T, minimum: usize, defaults: T, name: &str) -> Result<T> {
    if source.is_null() {
        return Err(invalid(&format!("{name} is NULL")));
    }
    let size = unsafe { source.cast::<usize>().read() };
    if !(minimum..=size_of::<T>()).contains(&size) {
        return Err(invalid(&format!("struct_size of {name} is not set, or nalix.h is newer than the library")));
    }
    let mut value = defaults;
    unsafe { std::ptr::copy_nonoverlapping(source.cast::<u8>(), (&raw mut value).cast(), size) };
    Ok(value)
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
