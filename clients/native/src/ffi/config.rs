use std::ffi::{c_char, CStr};
use std::ptr;
use std::time::Duration;

use super::invalid;
use crate::abstractions::status::Result;
use crate::sdk::options::SessionOptions;

/// `nalix_config_t`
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

/// Fills in the defaults. `url` must outlive the call to `nalix_session_create`.
///
/// # Safety
/// `config` must be null or point to a writable `nalix_config_t`.
#[no_mangle]
pub unsafe extern "C" fn nalix_config_init(config: *mut NalixConfig, url: *const c_char) {
    if config.is_null() {
        return;
    }
    let o = SessionOptions::new("");
    let ms = |d: Duration| d.as_millis() as u32;
    let defaults = NalixConfig {
        struct_size: size_of::<NalixConfig>(),
        url,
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
    };
    unsafe { config.write(defaults) };
}

/// # Safety
/// The pointers in `config` must be valid as the header describes.
pub(super) unsafe fn to_options(config: &NalixConfig) -> Result<SessionOptions> {
    if config.struct_size != size_of::<NalixConfig>() {
        return Err(invalid("nalix_config_t was not set up by nalix_config_init, or nalix.h is from another version"));
    }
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
