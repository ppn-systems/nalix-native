use std::ffi::{c_char, CStr};
use std::mem::offset_of;
use std::ptr;
use std::time::Duration;

use super::{invalid, read_sized};
use crate::abstractions::status::Result;
use crate::sdk::options::SessionOptions;

/// `nalix_config_t`. New members go to the end, as programs built with an older header pass a shorter struct.
#[repr(C)]
pub struct NalixConfig {
    pub struct_size: usize,
    pub url: *const c_char,
    pub server_public_key: *const u8,
    pub subprotocol: *const c_char,
    pub max_message_size: usize,
    pub compression_threshold: usize,
    pub connect_timeout_ms: u32,
    pub request_timeout_ms: u32,
    pub resume_timeout_ms: u32,
    pub reconnect_interval_ms: u32,
    pub max_reconnect_delay_ms: u32,
    pub max_reconnect_attempts: u32,
    pub keep_alive_interval_ms: u32,
    pub keep_alive_timeout_ms: u32,
    pub keep_alive_miss_threshold: u32,
    pub allow_tofu: bool,
    pub compression_enabled: bool,
    pub resume_enabled: bool,
    pub resume_fallback_to_handshake: bool,
    pub auto_reconnect: bool,
}

/// Size of the struct in 0.3.0, whose last member was `auto_reconnect`.
/// It includes padding with undefined content: the next member has to start behind it.
const V1_SIZE: usize = (offset_of!(NalixConfig, auto_reconnect) + 1).next_multiple_of(align_of::<NalixConfig>());

/// `nalix_config_init_sized` for programs built with the header of 0.3.0.
///
/// # Safety
/// `config` must be null or point to a writable `nalix_config_t` of that version.
#[no_mangle]
pub unsafe extern "C" fn nalix_config_init(config: *mut NalixConfig, url: *const c_char) {
    unsafe { nalix_config_init_sized(config, V1_SIZE, url) }
}

/// Fills in the defaults. `url` must outlive the call to `nalix_session_create`.
///
/// # Safety
/// `config` must be null or point to `struct_size` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn nalix_config_init_sized(config: *mut NalixConfig, struct_size: usize, url: *const c_char) {
    if config.is_null() {
        return;
    }
    let mut value = defaults();
    value.struct_size = struct_size;
    value.url = url;
    unsafe {
        config.cast::<u8>().write_bytes(0, struct_size);
        let known = struct_size.min(size_of::<NalixConfig>());
        ptr::copy_nonoverlapping((&raw const value).cast::<u8>(), config.cast(), known);
    }
}

fn defaults() -> NalixConfig {
    let o = SessionOptions::new("");
    let ms = |d: Duration| d.as_millis() as u32;
    NalixConfig {
        struct_size: size_of::<NalixConfig>(),
        url: ptr::null(),
        server_public_key: ptr::null(),
        subprotocol: c"nalix.v1".as_ptr(),
        max_message_size: o.max_message_size,
        compression_threshold: o.compression_threshold.unwrap_or(0),
        connect_timeout_ms: ms(o.connect_timeout),
        request_timeout_ms: ms(o.request_timeout),
        resume_timeout_ms: ms(o.resume_timeout),
        reconnect_interval_ms: ms(o.reconnect_interval),
        max_reconnect_delay_ms: ms(o.max_reconnect_delay),
        max_reconnect_attempts: o.max_reconnect_attempts,
        keep_alive_interval_ms: 0,
        keep_alive_timeout_ms: ms(o.keep_alive_timeout),
        keep_alive_miss_threshold: o.keep_alive_miss_threshold,
        allow_tofu: o.allow_tofu,
        compression_enabled: true,
        resume_enabled: o.resume_enabled,
        resume_fallback_to_handshake: o.resume_fallback_to_handshake,
        auto_reconnect: o.auto_reconnect,
    }
}

/// # Safety
/// `config` must be null or set up by `nalix_config_init`, and its pointers valid as the header describes.
pub(super) unsafe fn to_options(config: *const NalixConfig) -> Result<SessionOptions> {
    let config = unsafe { read_sized(config, V1_SIZE, defaults(), "config") }?;
    let ms = |v: u32| Duration::from_millis(v.into());
    let mut o = SessionOptions::new(unsafe { text(config.url, "url") }?.ok_or_else(|| invalid("url is NULL"))?);
    o.server_public_key = unsafe { config.server_public_key.cast::<[u8; 32]>().as_ref() }.copied();
    o.subprotocol = unsafe { text(config.subprotocol, "subprotocol") }?.map(str::to_owned);
    o.max_message_size = config.max_message_size;
    o.compression_threshold = config.compression_enabled.then_some(config.compression_threshold);
    o.connect_timeout = ms(config.connect_timeout_ms);
    o.request_timeout = ms(config.request_timeout_ms);
    o.resume_timeout = ms(config.resume_timeout_ms);
    o.reconnect_interval = ms(config.reconnect_interval_ms);
    o.max_reconnect_delay = ms(config.max_reconnect_delay_ms);
    o.max_reconnect_attempts = config.max_reconnect_attempts;
    o.keep_alive_interval = (config.keep_alive_interval_ms > 0).then(|| ms(config.keep_alive_interval_ms));
    o.keep_alive_timeout = ms(config.keep_alive_timeout_ms);
    o.keep_alive_miss_threshold = config.keep_alive_miss_threshold;
    o.allow_tofu = config.allow_tofu;
    o.resume_enabled = config.resume_enabled;
    o.resume_fallback_to_handshake = config.resume_fallback_to_handshake;
    o.auto_reconnect = config.auto_reconnect;
    Ok(o)
}

unsafe fn text<'a>(value: *const c_char, name: &str) -> Result<Option<&'a str>> {
    if value.is_null() {
        return Ok(None);
    }
    unsafe { CStr::from_ptr(value) }.to_str().map(Some).map_err(|_| invalid(&format!("{name} is not UTF-8")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StatusCode;

    /// A config followed by memory of the caller's.
    #[repr(C)]
    struct Guarded {
        config: NalixConfig,
        after: [u8; 64],
    }

    fn init(struct_size: usize) -> Guarded {
        let mut guarded = Guarded { config: defaults(), after: [0xAA; 64] };
        unsafe { nalix_config_init_sized((&raw mut guarded).cast(), struct_size, c"tcp://localhost:1".as_ptr()) };
        guarded
    }

    #[test]
    fn a_config_is_only_written_and_read_as_far_as_the_caller_knows_it() {
        let short = init(16);
        assert_eq!((short.config.struct_size, short.after), (16, [0xAA; 64]));
        assert_eq!(short.config.max_message_size, 1024 * 1024, "beyond the 16 bytes nothing may change");

        let current = init(size_of::<NalixConfig>());
        assert_eq!(current.after, [0xAA; 64]);
        assert_eq!(unsafe { to_options(&current.config) }.unwrap().url, "tcp://localhost:1");
        let newer = init(size_of::<NalixConfig>() + 8);
        assert_eq!((newer.after[7], newer.after[8]), (0, 0xAA));

        for config in [&short.config, &newer.config] {
            assert!(unsafe { to_options(config) }.is_err_and(|e| e.code == StatusCode::InvalidArgument));
        }
    }

    #[test]
    fn the_old_init_function_writes_the_old_struct() {
        let mut guarded = Guarded { config: defaults(), after: [0xAA; 64] };
        unsafe { nalix_config_init(&mut guarded.config, ptr::null()) };
        #[cfg(target_pointer_width = "64")]
        assert_eq!(guarded.config.struct_size, 96);
        assert_eq!(guarded.after, [0xAA; 64]);
    }

    #[test]
    fn members_an_older_caller_does_not_have_keep_their_default() {
        #[repr(C)]
        struct Grown {
            struct_size: usize,
            old: u64,
            new: u64,
        }
        let memory = [16u64, 7, 0xAAAA];
        let read = |size: usize| {
            let mut memory = memory;
            unsafe { memory.as_mut_ptr().cast::<usize>().write(size) };
            unsafe { read_sized(memory.as_ptr().cast(), 16, Grown { struct_size: 0, old: 1, new: 2 }, "x") }
        };
        assert_eq!(read(16).map(|g| (g.struct_size, g.old, g.new)).unwrap(), (16, 7, 2));
        assert_eq!(read(24).map(|g| g.new).unwrap(), 0xAAAA);
        assert!(read(8).is_err() && read(32).is_err());
    }
}
