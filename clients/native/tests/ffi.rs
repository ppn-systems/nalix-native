//! The C ABI against the test host: reconnect callbacks, channels, cancelling and options.

mod support;

use std::ffi::{c_void, CString};
use std::mem::MaybeUninit;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use nalix::ffi::*;
use nalix::{flags, ProtocolOpCode, StatusCode};
use support::*;

const WAIT: Duration = Duration::from_secs(5);
const OK: i32 = StatusCode::Ok as i32;

/// A session handle that may cross threads, as it may in C.
struct Handle<T>(*mut T);
unsafe impl<T> Send for Handle<T> {}

impl<T> Handle<T> {
    fn get(&self) -> *mut T {
        self.0
    }
}

fn connected(host: &Host) -> *mut NalixSession {
    let url = CString::new(host.address.as_str()).unwrap();
    let mut config = MaybeUninit::<NalixConfig>::uninit();
    let mut session = null_mut();
    unsafe {
        nalix_config_init_sized(config.as_mut_ptr(), size_of::<NalixConfig>(), url.as_ptr());
        let config = config.assume_init_mut();
        config.auto_reconnect = true;
        config.reconnect_interval_ms = 5;
        assert_eq!(nalix_session_create(config, &mut session), OK);
        assert_eq!(nalix_session_connect_with_resume(session, null_mut()), OK);
    }
    session
}

fn echo(session: *const NalixSession) -> i32 {
    unsafe { nalix_session_request(session, ECHO, b"login".as_ptr(), 5, 0, null_mut()) }
}

/// What a callback does and reports.
struct Script {
    log: Sender<&'static str>,
    status: AtomicI32,
    blocked: AtomicBool,
}

impl Script {
    fn new() -> (Arc<Self>, Receiver<&'static str>) {
        let (log, events) = channel();
        (Arc::new(Self { log, status: AtomicI32::new(OK), blocked: AtomicBool::new(false) }), events)
    }

    fn run(&self, name: &'static str, session: *const NalixSession) -> i32 {
        assert_eq!(echo(session), OK, "the callback must be able to log in");
        self.log.send(name).unwrap();
        while self.blocked.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(1));
        }
        self.log.send("done").unwrap();
        self.status.swap(OK, Ordering::SeqCst)
    }
}

unsafe extern "C" fn on_resumed(session: *const NalixSession, script: *mut c_void) -> i32 {
    unsafe { &*script.cast::<Script>() }.run("resumed", session)
}

unsafe extern "C" fn on_reauthenticate(session: *const NalixSession, script: *mut c_void) -> i32 {
    unsafe { &*script.cast::<Script>() }.run("reauthenticated", session)
}

unsafe extern "C" fn on_ready(script: *mut c_void) {
    unsafe { &*script.cast::<Script>() }.log.send("ready").unwrap();
}

#[test]
fn reconnect_callbacks_tell_a_resumed_session_from_a_new_one() {
    let host = Host::start();
    let session = connected(&host);
    let (script, events) = Script::new();
    let data = Arc::as_ptr(&script).cast_mut().cast();
    let next = || events.recv_timeout(WAIT).unwrap();
    unsafe {
        assert_eq!(nalix_session_on_resumed(null(), Some(on_resumed), data), StatusCode::InvalidArgument as i32);
        assert_eq!(nalix_session_on_resumed(session, Some(on_resumed), data), OK);
        assert_eq!(nalix_session_on_reauthenticate(session, Some(on_reauthenticate), data), OK);
        assert_eq!(nalix_session_on_ready(session, Some(on_ready), data), OK);
    }
    // The event of the first handshake may still come.
    while events.recv_timeout(Duration::from_millis(50)).is_ok() {}

    host.drop_connections();
    assert_eq!([next(), next(), next()], ["resumed", "done", "ready"]);

    // A failed attempt is repeated; by then the session of the new handshake can be resumed.
    script.status.store(StatusCode::PermissionDenied as i32, Ordering::SeqCst);
    host.behaviour.lock().unwrap().reject_resume = true;
    host.drop_connections();
    assert_eq!([next(), next()], ["reauthenticated", "done"]);
    host.behaviour.lock().unwrap().reject_resume = false;
    let retried = next();
    assert!(["resumed", "reauthenticated"].contains(&retried));
    assert_eq!([next(), next()], ["done", "ready"]);

    // A request of another thread waits for the callback.
    script.blocked.store(true, Ordering::SeqCst);
    host.drop_connections();
    next();
    let handle = Handle(session);
    let request = thread::spawn(move || echo(handle.get()));
    thread::sleep(Duration::from_millis(50));
    assert!(!request.is_finished());
    script.blocked.store(false, Ordering::SeqCst);
    assert_eq!(request.join().unwrap(), OK);
    assert_eq!([next(), next()], ["done", "ready"]);

    // Destroying waits for a callback that runs.
    script.blocked.store(true, Ordering::SeqCst);
    host.drop_connections();
    next();
    let handle = Handle(session);
    let destroy = thread::spawn(move || unsafe { nalix_session_destroy(handle.get()) });
    thread::sleep(Duration::from_millis(50));
    assert!(!destroy.is_finished());
    script.blocked.store(false, Ordering::SeqCst);
    destroy.join().unwrap();
    assert_eq!(events.try_iter().collect::<Vec<_>>(), ["done"]);
    let users = Arc::strong_count(&script);
    assert_eq!(users, 1);
}

unsafe extern "C" fn destroy(session: *const NalixSession, done: *mut c_void) -> i32 {
    unsafe {
        nalix_session_destroy(session.cast_mut());
        // A copy, because the test and its sender may be gone before `send` has returned.
        let done = (*done.cast::<Sender<()>>()).clone();
        done.send(()).unwrap();
    }
    OK
}

#[test]
fn a_reconnect_callback_may_destroy_the_session() {
    let host = Host::start();
    let session = connected(&host);
    let (sender, done) = channel::<()>();
    assert_eq!(unsafe { nalix_session_on_resumed(session, Some(destroy), (&raw const sender).cast_mut().cast()) }, OK);
    host.drop_connections();
    done.recv_timeout(WAIT).unwrap();
}

fn next(stream: *const NalixStream, timeout_ms: Option<u32>) -> Result<u8, i32> {
    unsafe {
        let mut packet = MaybeUninit::zeroed();
        let status = match timeout_ms {
            Some(ms) => nalix_stream_next_timeout(stream, ms, packet.as_mut_ptr()),
            None => nalix_stream_next(stream, packet.as_mut_ptr()),
        };
        let packet = packet.assume_init_mut();
        let value = if packet.payload_len > 0 { *packet.payload } else { 0 };
        nalix_packet_free(packet);
        if status == OK {
            Ok(value)
        } else {
            Err(status)
        }
    }
}

#[test]
fn channels_are_polled_and_cancelled() {
    let host = Host::start();
    let session = connected(&host);
    let (timeout, cancelled) = (Err(StatusCode::DeadlineExceeded as i32), Err(StatusCode::Cancelled as i32));
    let open = |opcode: u32, capacity: usize| {
        let mut stream = null_mut();
        assert_eq!(unsafe { nalix_session_channel(session, opcode, capacity, &mut stream) }, OK);
        stream
    };
    // In this order: what `all` has received has reached `bounded` before.
    let (bounded, all) = (open(u32::MAX, 2), open(u32::from(PUSH), 0));
    let mut none = null_mut();
    let out_of_range = unsafe { nalix_session_channel(session, 0x10000, 0, &mut none) };
    assert_eq!((out_of_range, none), (StatusCode::InvalidArgument as i32, null_mut()));

    assert_eq!(next(all, Some(0)), timeout);
    assert_eq!(unsafe { nalix_session_request(session, PUSH_THREE, null(), 0, 0, null_mut()) }, OK);
    assert_eq!([next(all, None), next(all, Some(5000)), next(all, None)], [Ok(0), Ok(1), Ok(2)]);
    assert_eq!([next(bounded, Some(0)), next(bounded, Some(0)), next(bounded, Some(0))], [Ok(1), Ok(2), timeout]);

    // A stream that is polled in vain goes on, too.
    let mut stream = null_mut();
    assert_eq!(unsafe { nalix_session_stream(session, STALLS_ONCE, null(), 0, 0, &mut stream) }, OK);
    assert_eq!([next(stream, None), next(stream, Some(1)), next(stream, Some(1))], [Ok(0), timeout, timeout]);

    for waiting in [stream, all] {
        let handle = Handle(waiting);
        let reader = thread::spawn(move || next(handle.get(), None));
        thread::sleep(Duration::from_millis(20));
        let started = Instant::now();
        unsafe { nalix_stream_cancel(waiting) };
        assert_eq!(reader.join().unwrap(), cancelled);
        assert!(started.elapsed() < WAIT);
        assert_eq!(next(waiting, Some(0)), Err(StatusCode::FailedPrecondition as i32));
    }
    unsafe { nalix_stream_cancel(null()) };
    assert_eq!(echo(session), OK);
    unsafe {
        nalix_session_destroy(session);
        [all, bounded, stream].into_iter().for_each(|s| nalix_stream_close(s));
    }
}

#[test]
fn requests_and_packets_with_options() {
    let host = Host::start();
    let session = connected(&host);
    let options = |change: fn(&mut NalixRequestOptions)| {
        let mut options = NalixRequestOptions { struct_size: size_of::<NalixRequestOptions>(), ..Default::default() };
        change(&mut options);
        options
    };
    let request = |opcode, options: *const NalixRequestOptions| unsafe {
        nalix_session_request_with(session, opcode, b"x".as_ptr(), 1, options, null_mut())
    };
    let invalid = StatusCode::InvalidArgument as i32;
    assert_eq!(request(ECHO, null()), OK);
    assert_eq!(request(ECHO, &options(|_| {})), OK);
    assert_eq!(request(ECHO, &options(|o| o.struct_size = 0)), invalid);
    assert_eq!(request(ECHO, &options(|o| o.struct_size += 8)), invalid);
    assert_eq!(request(ECHO, &options(|o| o.encrypt = 3)), invalid);

    assert_eq!(request(BUSY_ONCE, null()), StatusCode::ResourceExhausted as i32);
    let retry = options(|o| {
        o.retry_count = 1;
        o.retry_on_rejection = true;
    });
    assert_eq!(request(BUSY_ONCE, &retry), OK);
    let twice = options(|o| {
        o.timeout_ms = 20;
        o.retry_count = 1;
    });
    assert_eq!(request(SILENT, &twice), StatusCode::DeadlineExceeded as i32);
    assert_eq!(host.count(SILENT), 2);

    let send = |sequence_id, encrypt| {
        host.headers.lock().unwrap().clear();
        let mut sent = 0;
        let status = unsafe { nalix_session_send_with(session, SILENT, null(), 0, sequence_id, encrypt, &mut sent) };
        assert_eq!((status, echo(session)), (OK, OK));
        let headers = host.headers.lock().unwrap();
        let header = headers.iter().find(|h| h.opcode == SILENT).unwrap();
        assert_eq!(header.sequence_id, sent);
        (sent, header.flags & flags::ENCRYPTED != 0)
    };
    assert_eq!(send(4242, 0), (4242, true));
    assert_eq!(send(4243, 1), (4243, true));
    let (id, encrypted) = send(0, 2);
    assert!(id != 0 && !encrypted);
    assert_eq!(host.count(ProtocolOpCode::SESSION_INIT.0), 1);
    unsafe { nalix_session_destroy(session) };
}

#[test]
fn a_token_cancels_requests_without_the_session() {
    let host = Host::start();
    let session = connected(&host);
    let mut token = null_mut();
    unsafe {
        assert_eq!(nalix_cancel_token_create(null_mut()), StatusCode::InvalidArgument as i32);
        assert_eq!(nalix_cancel_token_create(&mut token), OK);
    }
    let request = move |session: Handle<NalixSession>, token: Handle<NalixCancelToken>, opcode| {
        let size = size_of::<NalixRequestOptions>();
        let options = NalixRequestOptions { struct_size: size, cancel: token.get(), ..Default::default() };
        unsafe { nalix_session_request_with(session.get(), opcode, null(), 0, &options, null_mut()) }
    };
    assert_eq!(request(Handle(session), Handle(token), ECHO), OK);

    let handles = [(); 2].map(|()| (Handle(session), Handle(token)));
    let waiting = handles.map(|(session, token)| thread::spawn(move || request(session, token, SILENT)));
    while host.count(SILENT) < 2 {
        thread::sleep(Duration::from_millis(1));
    }
    let started = Instant::now();
    unsafe { nalix_cancel_token_cancel(token) };
    let cancelled = StatusCode::Cancelled as i32;
    assert_eq!(waiting.map(|w| w.join().unwrap()), [cancelled; 2]);
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(request(Handle(session), Handle(token), ECHO), cancelled);
    assert_eq!(host.count(ECHO), 1);
    assert_eq!(echo(session), OK);
    unsafe {
        nalix_cancel_token_cancel(null());
        nalix_cancel_token_destroy(token);
        nalix_cancel_token_destroy(null_mut());
        nalix_session_destroy(session);
    }
}

/// The options of a program whose `nalix.h` had no `cancel` yet end where that member begins now.
#[test]
fn options_without_a_token_are_accepted() {
    let host = Host::start();
    let session = connected(&host);
    let before = std::mem::offset_of!(NalixRequestOptions, cancel);
    let garbage = std::ptr::dangling::<NalixCancelToken>();
    let options = NalixRequestOptions { struct_size: before, cancel: garbage, ..Default::default() };
    assert_eq!(unsafe { nalix_session_request_with(session, ECHO, null(), 0, &options, null_mut()) }, OK);
    unsafe { nalix_session_destroy(session) };
}
