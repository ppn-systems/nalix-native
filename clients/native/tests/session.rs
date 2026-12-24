mod support;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use nalix::environment::random::secure_random;
use nalix::*;
use support::*;

const WAIT: Duration = Duration::from_secs(5);

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn connected(options: SessionOptions) -> Session {
    let session = Session::new(options).unwrap();
    session.connect_with_resume().unwrap();
    session
}

fn echo(session: &Session, payload: &[u8]) {
    let reply = session.request::<Packet>(&Packet::new(ECHO, payload)).unwrap();
    assert!(reply.payload == payload, "echo of {} bytes differs", payload.len());
}

fn events<T: Send + 'static>(subscribe: impl FnOnce(std::sync::mpsc::Sender<T>) -> Subscription) -> Receiver<T> {
    let (sender, receiver) = channel();
    subscribe(sender).detach();
    receiver
}

fn until(what: &str, condition: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        thread::sleep(ms(2));
    }
}

#[test]
fn handshake_then_requests_of_every_size() {
    let host = Host::start();
    let session = connected(host.options());
    assert!(session.state().is_encrypted());
    assert_eq!(session.state().trusted_server_key(), Some(&host.public_key));
    for size in [0, 1, 511, 512, 31_900, 32_000, 100_000] {
        echo(&session, &vec![7; size]);
        let noise: Vec<u8> = (0..size.div_ceil(32)).flat_map(|_| secure_random::<32>().unwrap()).take(size).collect();
        echo(&session, &noise);
    }
    let too_large = secure_random::<2048>().unwrap();
    let mut options = host.options();
    options.max_message_size = 1024;
    let error = connected(options).send(&Packet::new(ECHO, too_large)).unwrap_err();
    assert_eq!(error.code, StatusCode::ResourceExhausted);
}

#[test]
fn concurrent_requests_get_their_own_replies() {
    let host = Host::start();
    let session = connected(host.options());
    let threads: Vec<_> = (0..8u8)
        .map(|n| {
            let session = session.clone();
            thread::spawn(move || (0..50u8).for_each(|i| echo(&session, &[n, i])))
        })
        .collect();
    threads.into_iter().for_each(|t| t.join().unwrap());
}

#[test]
fn a_pinned_key_must_match_and_tofu_can_be_off() {
    let host = Host::start();
    let mut options = host.options();
    options.server_public_key = Some([9; 32]);
    let error = Session::new(options.clone()).unwrap().connect_with_resume().unwrap_err();
    assert_eq!(error.code, StatusCode::Unauthenticated);
    options.server_public_key = Some(host.public_key);
    options.allow_tofu = false;
    echo(&connected(options.clone()), b"pinned");
    options.server_public_key = None;
    let error = Session::new(options).unwrap().connect_with_resume().unwrap_err();
    assert_eq!(error.code, StatusCode::PermissionDenied);
}

#[test]
fn proof_of_work_is_solved_on_demand() {
    let host = Host::start();
    host.behaviour.lock().unwrap().pow_difficulty = 8;
    echo(&connected(host.options()), b"admitted");
    assert_eq!(host.count(ProtocolOpCode::POW_PROOF.0), 1);
}

#[test]
fn tampered_handshakes_are_refused() {
    let host = Host::start();
    host.behaviour.lock().unwrap().zero_ephemeral_key = true;
    let session = Session::new(host.options()).unwrap();
    assert_eq!(session.connect_with_resume().unwrap_err().code, StatusCode::Unauthenticated);

    host.behaviour.lock().unwrap().zero_ephemeral_key = false;
    host.behaviour.lock().unwrap().forge_finish_proof = true;
    assert_eq!(session.connect_with_resume().unwrap_err().code, StatusCode::Unauthenticated);
    assert!(!session.state().is_encrypted() && !session.state().can_resume(), "no key may stay installed");
    assert_eq!(session.state().trusted_server_key(), None);
}

#[test]
fn a_session_resumes_with_its_key() {
    let host = Host::start();
    let first = connected(host.options());
    echo(&first, b"one");
    first.disconnect();
    assert_eq!(first.connectivity(), ConnectivityState::Shutdown);

    let outcome = first.connect_with_resume().unwrap();
    assert!(outcome.resumed);
    echo(&first, b"two");
    first.disconnect();

    let second = Session::with_state(host.options(), first.state()).unwrap();
    assert!(second.connect_with_resume().unwrap().resumed);
    echo(&second, b"three");
    assert_eq!(host.count(ProtocolOpCode::SESSION_INIT.0), 1);
}

#[test]
fn a_rejected_resume_falls_back_to_a_handshake_on_a_new_connection() {
    let host = Host::start();
    let session = connected(host.options());
    session.disconnect();
    host.behaviour.lock().unwrap().reject_resume = true;
    let before = host.connections();
    let outcome = session.connect_with_resume().unwrap();
    assert_eq!(outcome, ConnectOutcome { resumed: false, reason: ProtocolReason::SESSION_EXPIRED });
    assert_eq!(host.connections(), before + 2);
    echo(&session, b"fresh");
}

#[test]
fn why_a_session_was_not_resumed() {
    let host = Host::start();
    // Establishes a session, then connects again to a host that behaves as told.
    let reconnect = |behave: fn(&mut Behaviour), change: fn(&mut SessionOptions)| {
        *host.behaviour.lock().unwrap() = Behaviour::default();
        let first = connected(host.options());
        first.disconnect();
        behave(&mut host.behaviour.lock().unwrap());
        let mut options = host.options();
        if host.behaviour.lock().unwrap().ignore_resume {
            options.resume_timeout = ms(50); // not for the others, which a busy machine may keep waiting
        }
        change(&mut options);
        let session = Session::with_state(options, first.state()).unwrap();
        session.connect_with_resume().inspect(|_| echo(&session, b"works either way"))
    };
    let handshake_because = |reason| ConnectOutcome { resumed: false, reason };

    let no_change = |_: &mut SessionOptions| {};
    let disabled = reconnect(|_| {}, |o| o.resume_enabled = false).unwrap();
    assert_eq!(disabled, handshake_because(ProtocolReason::LOCAL_POLICY));
    let ignored = reconnect(|b| b.ignore_resume = true, no_change).unwrap();
    assert_eq!(ignored, handshake_because(ProtocolReason::TIMEOUT));
    assert!(!reconnect(|b| b.reflect_resume_proof = true, no_change).unwrap().resumed);

    // Without the fallback the reason is the error.
    let cases: [(fn(&mut Behaviour), _, _); 3] = [
        (|b| b.reject_resume = true, StatusCode::Unavailable, ProtocolReason::SESSION_EXPIRED),
        (|b| b.ignore_resume = true, StatusCode::Unavailable, ProtocolReason::TIMEOUT),
        (|b| b.reflect_resume_proof = true, StatusCode::Unauthenticated, ProtocolReason::NONE),
    ];
    for (behave, code, reason) in cases {
        let handshakes = host.count(ProtocolOpCode::SESSION_INIT.0);
        let error = reconnect(behave, |o| o.resume_fallback_to_handshake = false).unwrap_err();
        assert_eq!((error.code, error.details.reason), (code, reason));
        assert_eq!(host.count(ProtocolOpCode::SESSION_INIT.0), handshakes + 1, "only the first connection's own");
    }

    let fresh = Session::new(host.options()).unwrap();
    fresh.connect().unwrap();
    assert_eq!(fresh.resume().unwrap(), ProtocolReason::SESSION_NOT_FOUND);
}

#[test]
fn disconnecting_during_a_resume_does_not_reconnect() {
    let host = Host::start();
    let session = connected(host.options());
    session.disconnect();
    host.behaviour.lock().unwrap().ignore_resume = true;
    let waiting = {
        let session = session.clone();
        thread::spawn(move || session.connect_with_resume())
    };
    until("the resume to arrive", || host.count(ProtocolOpCode::SESSION_SIGNAL.0) == 1);
    let connections = host.connections();
    session.disconnect();
    assert_eq!(waiting.join().unwrap().unwrap_err().code, StatusCode::Cancelled);
    assert_eq!(host.connections(), connections);
    assert!(!session.is_connected());
}

#[test]
fn an_unanswered_handshake_times_out() {
    let host = Host::start();
    host.behaviour.lock().unwrap().ignore_handshake = true;
    let mut options = host.options();
    options.connect_timeout = ms(100);
    let session = Session::new(options).unwrap();
    assert_eq!(session.connect_with_resume().unwrap_err().code, StatusCode::DeadlineExceeded);
    assert!(!session.state().is_encrypted());
}

#[test]
fn a_key_trusted_on_first_use_is_reported_once() {
    let host = Host::start();
    let (sender, trusted) = channel();
    let mut options = host.options();
    options.on_server_key_trusted = Some(Arc::new(move |key: &[u8; 32]| sender.send(*key).unwrap()));
    let session = connected(options.clone());
    session.disconnect();
    session.connect_with_resume().unwrap();
    assert_eq!(trusted.try_iter().collect::<Vec<_>>(), [host.public_key]);
    // A pinned key is known already.
    options.server_public_key = Some(host.public_key);
    connected(options);
    assert_eq!(trusted.try_iter().count(), 0);
}

/// Accepts one connection and writes `bytes` to it, one at a time, then keeps it open.
fn raw_host(bytes: Vec<u8>) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("tcp://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        let mut stream = listener.accept().unwrap().0;
        stream.set_nodelay(true).unwrap();
        let _ = stream.read_exact(&mut [0; 2]); // the client is listening
        bytes.iter().for_each(|b| stream.write_all(&[*b]).unwrap());
        let _ = stream.read_to_end(&mut Vec::new());
    });
    url
}

#[test]
fn malformed_tcp_streams_end_the_connection() {
    let push = |payload: &[u8]| Packet::new(PUSH, payload).encode();
    let framed = |frame: Vec<u8>| [&(frame.len() as u16 + 2).to_le_bytes()[..], &frame].concat();
    let encrypted = Packet::new(PUSH, b"no key yet").with_flags(flags::ENCRYPTED).encode();
    let bytes = [framed(push(b"one")), framed(encrypted), framed(push(b"two")), vec![1, 0]].concat();

    let session = Session::new(SessionOptions::new(raw_host(bytes))).unwrap();
    let packets = events(|tx| session.on_packet(move |p| tx.send(p.payload.clone()).unwrap()));
    let errors = events(|tx| session.on_error(move |e| tx.send(e.code).unwrap()));
    let ends = events(|tx| session.on_disconnected(move |e| tx.send(e.clone()).unwrap()));
    session.connect().unwrap();
    session.send(&Packet::new(ECHO, b"")).unwrap();
    assert_eq!(packets.recv_timeout(WAIT).unwrap(), b"one");
    assert_eq!(packets.recv_timeout(WAIT).unwrap(), b"two");
    assert_eq!(errors.recv_timeout(WAIT).unwrap(), StatusCode::FailedPrecondition);
    let end = ends.recv_timeout(WAIT).unwrap();
    assert_eq!((end.code, end.details.reason), (StatusCode::DataLoss, ProtocolReason::PROTOCOL_ERROR));
}

#[test]
fn a_reflected_resume_proof_is_refused() {
    let host = Host::start();
    let session = connected(host.options());
    session.disconnect();
    host.behaviour.lock().unwrap().reflect_resume_proof = true;
    session.connect().unwrap();
    assert_eq!(session.resume().unwrap_err().code, StatusCode::Unauthenticated);
}

#[test]
fn rekey_and_cipher_update_keep_the_session_working_under_load() {
    let host = Host::start();
    let session = connected(host.options());
    let switch = || {
        for _ in 0..5 {
            session.rekey(WAIT).unwrap();
            session.update_cipher(CipherSuiteType::SALSA20_POLY1305, WAIT).unwrap();
            echo(&session, b"salsa");
            session.update_cipher(CipherSuiteType::CHACHA20_POLY1305, WAIT).unwrap();
        }
    };
    thread::scope(|scope| {
        scope.spawn(|| (0..200u8).for_each(|i| echo(&session, &[i])));
        scope.spawn(switch);
        switch();
    });
    assert_eq!(session.update_cipher(CipherSuiteType::CHACHA20, WAIT).unwrap_err().code, StatusCode::Unimplemented);
    let plain = Session::new(host.options()).unwrap();
    assert_eq!(plain.rekey(WAIT).unwrap_err().code, StatusCode::FailedPrecondition);
}

#[test]
fn a_cipher_update_lost_with_the_connection_takes_a_new_handshake() {
    let host = Host::start();
    let session = connected(host.options());
    host.behaviour.lock().unwrap().drop_at_switch = true;
    session.update_cipher(CipherSuiteType::SALSA20_POLY1305, WAIT).unwrap_err();
    // The host has kept the old cipher. A resume would succeed and not tell.
    assert!(!session.connect_with_resume().unwrap().resumed);
    echo(&session, b"one cipher on both sides");
}

#[test]
fn time_sync_measures_the_offset() {
    let host = Host::start();
    let session = connected(host.options());
    assert!(session.ping(WAIT).unwrap() < WAIT);
    let offset = session.sync_time(WAIT).unwrap().offset_ms;
    assert!((offset - 60_000.0).abs() < 1000.0, "{offset}");
    host.behaviour.lock().unwrap().broken_clock = true;
    assert_eq!(session.sync_time(WAIT).unwrap_err().code, StatusCode::DataLoss);
}

#[test]
fn rejections_carry_the_hints_and_retry_only_when_asked() {
    let host = Host::start();
    let session = connected(host.options());
    let request = Packet::new(BUSY_ONCE, b"x");
    let error = session.request::<Packet>(&request).unwrap_err();
    assert_eq!(error.code, StatusCode::ResourceExhausted);
    let d = &error.details;
    assert_eq!((d.reason, d.retry_after_ms, d.credit, d.transient), (ProtocolReason::RATE_LIMITED, 30, 4, true));

    let started = Instant::now();
    let options = RequestOptions { retry_count: 1, retry_on_rejection: true, ..Default::default() };
    assert_eq!(session.request_with::<Packet>(&request, &options).unwrap().payload, b"x");
    assert!(started.elapsed() >= ms(30));
}

#[test]
fn timeouts_are_retried_within_the_deadline() {
    let host = Host::start();
    let session = connected(host.options());
    let options = RequestOptions { timeout: Some(ms(20)), retry_count: 2, ..Default::default() };
    let request = Packet::new(SILENT, b"");
    assert_eq!(session.request_with::<Packet>(&request, &options).unwrap_err().code, StatusCode::DeadlineExceeded);
    until("three attempts", || host.count(SILENT) == 3);
    let started = Instant::now();
    let options = RequestOptions { retry_count: 1000, deadline: Some(ms(100)), ..options };
    assert!(session.request_with::<Packet>(&request, &options).is_err());
    assert!(started.elapsed() < ms(1000));
}

#[test]
fn pushes_replays_and_corrupt_frames() {
    let host = Host::start();
    let session = connected(host.options());
    let pushes = events(|tx| {
        session.on_opcode(PUSH, move |p| {
            let _ = tx.send(p.payload[0]);
        })
    });
    let errors = events(|tx| {
        session.on_error(move |e| {
            let _ = tx.send(e.clone());
        })
    });

    session.request::<Packet>(&Packet::new(PUSH_THREE, b"")).unwrap();
    assert_eq!((0..3).map(|_| pushes.recv_timeout(WAIT).unwrap()).collect::<Vec<_>>(), [0, 1, 2]);

    session.request::<Packet>(&Packet::new(REPLAY, b"once")).unwrap();
    assert_eq!(errors.recv_timeout(WAIT).unwrap().details.reason, ProtocolReason::REPLAY_DETECTED);

    let error = session.request::<Packet>(&Packet::new(CORRUPT, b"?")).unwrap_err();
    assert_eq!(error.code, StatusCode::Unauthenticated);
    echo(&session, b"still alive");
}

#[test]
fn a_callback_may_make_requests() {
    let host = Host::start();
    let session = connected(host.options());
    let inner = session.clone();
    let done = events(|tx| {
        session.on_opcode(PUSH, move |_| {
            echo(&inner, b"from a callback");
            let _ = tx.send(());
        })
    });
    session.send(&Packet::new(PUSH_THREE, b"")).unwrap();
    (0..3).for_each(|_| done.recv_timeout(WAIT).unwrap());
}

#[test]
fn a_dropped_subscription_and_a_panicking_callback_do_no_harm() {
    let host = Host::start();
    let session = connected(host.options());
    session.on_packet(|_| panic!("expected in this test")).detach();
    let calls = Arc::new(AtomicU32::new(0));
    let counter = calls.clone();
    drop(session.on_packet(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    }));
    let pushes = events(|tx| {
        session.on_opcode(PUSH, move |_| {
            let _ = tx.send(());
        })
    });
    session.send(&Packet::new(PUSH_THREE, b"")).unwrap();
    (0..3).for_each(|_| pushes.recv_timeout(WAIT).unwrap());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn a_lost_connection_fails_requests_and_disconnect_cancels_them() {
    let host = Host::start();
    let session = connected(host.options());
    let error = session.request::<Packet>(&Packet::new(HANG_UP, b"")).unwrap_err();
    assert_eq!(error.code, StatusCode::Unavailable);
    assert_eq!(session.connectivity(), ConnectivityState::TransientFailure);
    assert_eq!(session.send(&Packet::new(ECHO, b"")).unwrap_err().code, StatusCode::Unavailable);

    session.connect_with_resume().unwrap();
    let waiting = {
        let session = session.clone();
        thread::spawn(move || session.request::<Packet>(&Packet::new(SILENT, b"")))
    };
    until("the request to arrive", || host.count(SILENT) == 1);
    let started = Instant::now();
    session.disconnect();
    assert_eq!(waiting.join().unwrap().unwrap_err().code, StatusCode::Cancelled);
    assert!(started.elapsed() < ms(2500));
}

fn reconnecting(host: &Host) -> SessionOptions {
    let mut options = host.options();
    options.auto_reconnect = true;
    options.reconnect_interval = ms(5);
    options
}

#[test]
fn auto_reconnect_resumes_and_runs_the_hook_before_ready() {
    let host = Host::start();
    let (tx, order) = channel();
    let hook = tx.clone();
    let mut options = reconnecting(&host);
    options.on_resumed = Some(Arc::new(move |session: &Session| {
        echo(session, b"from the hook");
        let _ = hook.send("resumed");
        Ok(())
    }));
    let session = connected(options);
    session
        .on_ready(move || {
            let _ = tx.send("ready");
        })
        .detach();
    let _ = order.recv_timeout(ms(50)); // the handshake's own ready event may still arrive

    for _ in 0..3 {
        host.drop_connections();
        until("the loss to be noticed", || {
            session.connectivity() != ConnectivityState::Ready || !order_is_empty(&session)
        });
        echo_after_recovery(&session);
        assert_eq!(order.recv_timeout(WAIT).unwrap(), "resumed");
        assert_eq!(order.recv_timeout(WAIT).unwrap(), "ready");
    }
    assert_eq!(host.count(ProtocolOpCode::SESSION_INIT.0), 1);
}

/// The loss may be over before a poll sees it; a request then simply works.
fn order_is_empty(session: &Session) -> bool {
    session.wait_until_ready(Some(ms(1))).is_err()
}

fn echo_after_recovery(session: &Session) {
    until("the session to recover", || {
        session.wait_until_ready(Some(WAIT)).is_ok() && session.request::<Packet>(&Packet::new(ECHO, b"back")).is_ok()
    });
}

#[test]
fn auto_reconnect_reauthenticates_when_the_session_is_gone() {
    let host = Host::start();
    let mut options = reconnecting(&host);
    let (tx, reauthenticated) = channel();
    options.on_reauthenticate = Some(Arc::new(move |_: &Session| {
        let _ = tx.send(());
        Ok(())
    }));
    let session = connected(options);
    host.behaviour.lock().unwrap().reject_resume = true;
    host.drop_connections();
    reauthenticated.recv_timeout(WAIT).unwrap();
    echo_after_recovery(&session);
}

#[test]
fn auto_reconnect_gives_up_after_failing_hooks_and_stops_on_disconnect() {
    let host = Host::start();
    let mut options = reconnecting(&host);
    options.max_reconnect_attempts = 2;
    let calls = Arc::new(AtomicU32::new(0));
    let counter = calls.clone();
    options.on_resumed = Some(Arc::new(move |_: &Session| {
        counter.fetch_add(1, Ordering::SeqCst);
        Err(NalixError::new(StatusCode::PermissionDenied, "login failed"))
    }));
    let session = connected(options.clone());
    host.drop_connections();
    until("giving up", || calls.load(Ordering::SeqCst) == 2 && session.wait_until_ready(Some(ms(200))).is_err());
    assert!(session.wait_until_ready(None).unwrap_err().message.contains("2 attempt"));

    options.reconnect_interval = ms(200);
    let session = connected(options);
    host.drop_connections();
    until("the loss", || !session.is_connected());
    let connections = host.connections();
    session.disconnect();
    thread::sleep(ms(300));
    assert_eq!(host.connections(), connections);
    assert_eq!(session.connectivity(), ConnectivityState::Shutdown);
}

#[test]
fn keep_alive_drops_a_silent_connection() {
    let host = Host::start();
    let mut options = host.options();
    options.keep_alive_interval = Some(ms(10));
    options.keep_alive_timeout = ms(50);
    options.keep_alive_miss_threshold = 2;
    let session = connected(options);
    thread::sleep(ms(100));
    assert!(session.is_connected());
    host.behaviour.lock().unwrap().ignore_pings = true;
    let error = session.request::<Packet>(&Packet::new(SILENT, b"")).unwrap_err();
    assert_eq!(error.details.reason, ProtocolReason::KEEPALIVE_FAILED);
}

#[test]
fn connecting_fails_with_the_reason() {
    let connect = |url: &str, timeout: u64| {
        let mut options = SessionOptions::new(url);
        options.connect_timeout = ms(timeout);
        Session::new(options).unwrap().connect().unwrap_err()
    };
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    // Windows tries a closed port again for about two seconds before it reports the refusal.
    let refused = connect(&format!("tcp://127.0.0.1:{port}"), 10_000);
    assert_eq!(refused.details.reason, ProtocolReason::CONNECTION_REFUSED);
    for url in ["", "127.0.0.1", "http://x/", "tcp://127.0.0.1", "ws://"] {
        assert_eq!(connect(url, 300).code, StatusCode::InvalidArgument, "{url}");
    }
    // Accepts the connection but never answers the WebSocket handshake.
    let mute = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let started = Instant::now();
    let error = connect(&format!("ws://{}/ws", mute.local_addr().unwrap()), 300);
    assert_eq!(error.code, StatusCode::DeadlineExceeded);
    assert!(started.elapsed() < ms(1500));
}

#[test]
fn dropping_the_last_handle_closes_the_connection() {
    let host = Host::start();
    let session = connected(host.options());
    assert_eq!(host.open_peers(), 1);
    drop(session);
    until("the host to see the end", || host.open_peers() == 0);
}

#[test]
fn what_was_sent_arrives_although_the_last_handle_is_dropped() {
    let host = Host::start();
    for _ in 0..50 {
        connected(host.options()).send(&Packet::new(ECHO, b"last words")).unwrap();
    }
    until("every packet to arrive", || host.count(ECHO) == 50);

    // The keep-alive thread sleeps, but must not keep the connection.
    let mut options = host.options();
    options.keep_alive_interval = Some(Duration::from_secs(60));
    drop(connected(options));
    until("the host to see the end", || host.open_peers() == 0);
}

#[test]
fn a_recovery_does_not_end_without_authentication() {
    let host = Host::start();
    let mut options = reconnecting(&host);
    let calls = Arc::new(AtomicU32::new(0));
    let counter = calls.clone();
    options.on_reauthenticate = Some(Arc::new(move |_: &Session| {
        counter.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }));
    let session = connected(options.clone());
    {
        let mut behaviour = host.behaviour.lock().unwrap();
        behaviour.reject_resume = true;
        behaviour.drop_at_proof = true;
    }
    host.drop_connections();
    until("the failed handshake", || host.count(ProtocolOpCode::SESSION_PROOF.0) >= 2);
    session.wait_until_ready(Some(WAIT)).unwrap();
    assert!(session.state().is_encrypted());
    echo(&session, b"password");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(host.count(ProtocolOpCode::SESSION_PROOF.0), 3);

    // The same when the first handshake of all was cut.
    host.behaviour.lock().unwrap().drop_at_proof = true;
    let session = Session::new(options).unwrap();
    assert_eq!(session.connect_with_resume().unwrap_err().code, StatusCode::Unavailable);
    session.wait_until_ready(Some(WAIT)).unwrap();
    assert!(session.state().is_encrypted());
    echo(&session, b"password");
    assert!(host.saw_no_plaintext());
}

#[test]
fn a_session_that_only_connects_is_only_reopened() {
    let host = Host::start();
    let session = Session::new(reconnecting(&host)).unwrap();
    session.connect().unwrap();
    until("the connection", || host.connections() == 1);
    host.drop_connections();
    until("the next one", || host.connections() == 1);
    session.wait_until_ready(Some(WAIT)).unwrap();
    echo(&session, b"plain");
    assert_eq!(host.count(ProtocolOpCode::SESSION_INIT.0), 0);
}

#[test]
fn a_panicking_hook_counts_as_a_failed_attempt() {
    let host = Host::start();
    let mut options = reconnecting(&host);
    options.max_reconnect_attempts = 3;
    let calls = Arc::new(AtomicU32::new(0));
    let counter = calls.clone();
    options.on_resumed = Some(Arc::new(move |_: &Session| {
        assert!(counter.fetch_add(1, Ordering::SeqCst) != 0, "expected in this test");
        Ok(())
    }));
    let session = connected(options.clone());
    host.drop_connections();
    until("the second attempt", || calls.load(Ordering::SeqCst) == 2);
    session.wait_until_ready(Some(WAIT)).unwrap();
    echo(&session, b"recovered");
    session.disconnect(); // the host remembers one session only

    options.on_resumed = Some(Arc::new(|_: &Session| panic!("expected in this test")));
    let session = connected(options);
    let ends = events(|tx| session.on_disconnected(move |e| tx.send(e.message.clone()).unwrap()));
    host.drop_connections();
    ends.recv_timeout(WAIT).unwrap();
    let error = session.wait_until_ready(Some(WAIT)).unwrap_err();
    assert!(error.message.contains("3 attempt"), "{}", error.message);
}

#[test]
fn a_panic_over_a_trusted_key_changes_nothing() {
    let host = Host::start();
    let mut options = host.options();
    options.on_server_key_trusted = Some(Arc::new(|_: &[u8; 32]| panic!("expected in this test")));
    options.keep_alive_interval = Some(ms(10));
    options.keep_alive_timeout = ms(50);
    let session = connected(options);
    echo(&session, b"fine");
    host.behaviour.lock().unwrap().ignore_pings = true;
    let error = session.request::<Packet>(&Packet::new(SILENT, b"")).unwrap_err();
    assert_eq!(error.details.reason, ProtocolReason::KEEPALIVE_FAILED);
}

#[test]
fn keep_alive_lets_a_slow_hook_finish() {
    let host = Host::start();
    let mut options = reconnecting(&host);
    options.keep_alive_interval = Some(ms(20));
    options.keep_alive_miss_threshold = 2;
    let calls = Arc::new(AtomicU32::new(0));
    let (counter, pings) = (calls.clone(), host.seen.clone());
    options.on_resumed = Some(Arc::new(move |session: &Session| {
        counter.fetch_add(1, Ordering::SeqCst);
        pings.lock().unwrap().clear();
        for _ in 0..10 {
            session.request::<Packet>(&Packet::new(ECHO, b"loading"))?;
            thread::sleep(ms(20));
        }
        let pings = pings.lock().unwrap().iter().filter(|o| **o == ProtocolOpCode::SYSTEM_TIMESYNC.0).count();
        assert!(pings > 0, "a dead connection would go unnoticed");
        Ok(())
    }));
    let session = connected(options);
    let ends = events(|tx| session.on_disconnected(move |e| tx.send(e.details.reason).unwrap()));
    host.drop_connections();
    assert_ne!(ends.recv_timeout(WAIT).unwrap(), ProtocolReason::KEEPALIVE_FAILED);
    session.wait_until_ready(Some(WAIT)).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(ends.try_iter().count(), 0);
}

#[test]
fn a_connection_lost_during_a_resume_is_replaced_by_the_caller() {
    let host = Host::start();
    let hooks = Arc::new(AtomicU32::new(0));
    let mut options = reconnecting(&host);
    let (resumed, reauthenticated) = (hooks.clone(), hooks.clone());
    options.on_resumed = Some(Arc::new(move |_: &Session| {
        resumed.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }));
    options.on_reauthenticate = Some(Arc::new(move |_: &Session| {
        reauthenticated.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }));
    let cases: [(fn(&mut Behaviour), _); 2] = [
        (|b| b.drop_at_resume = true, ProtocolReason::NETWORK_ERROR),
        (|b| b.reject_resume = true, ProtocolReason::SESSION_EXPIRED),
    ];
    for (behave, reason) in cases {
        *host.behaviour.lock().unwrap() = Behaviour::default();
        let first = connected(host.options());
        first.disconnect();
        behave(&mut host.behaviour.lock().unwrap());
        for _ in 0..20 {
            let session = Session::with_state(options.clone(), first.state()).unwrap();
            let ends = events(|tx| session.on_disconnected(move |e| tx.send(e.code).unwrap()));
            let outcome = session.connect_with_resume().unwrap();
            assert_eq!(outcome, ConnectOutcome { resumed: false, reason });
            echo(&session, b"fresh");
            session.disconnect();
            assert_eq!(ends.recv_timeout(WAIT).unwrap(), StatusCode::Cancelled, "the replaced one is no event");
        }
    }
    assert_eq!(hooks.load(Ordering::SeqCst), 0);
}

#[test]
fn a_connection_that_cannot_be_replaced_counts_as_lost() {
    let host = Host::start();
    let first = connected(host.options());
    first.disconnect();

    // Accepts one connection, drops it at the resume and is gone.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut options = reconnecting(&host);
    options.url = format!("tcp://{}", listener.local_addr().unwrap());
    options.connect_timeout = ms(500);
    options.reconnect_interval = Duration::from_secs(60);
    thread::spawn(move || {
        let mut stream = listener.accept().unwrap().0;
        drop(listener);
        std::io::Read::read_exact(&mut stream, &mut [0; 2]).unwrap();
    });
    let session = Session::with_state(options, first.state()).unwrap();
    let ends = events(|tx| session.on_disconnected(move |e| tx.send(e.code).unwrap()));
    assert!(session.connect_with_resume().is_err());
    assert_eq!(ends.recv_timeout(WAIT).unwrap(), StatusCode::Unavailable);
    let error = session.wait_until_ready(Some(ms(1))).unwrap_err();
    assert!(error.message.contains("did not reconnect in time"), "a recovery must be running: {}", error.message);
    session.disconnect();
    assert_eq!(ends.try_iter().count(), 0, "reported twice");
}

#[test]
fn disconnecting_ends_the_pause_before_a_retry() {
    let host = Host::start();
    let session = connected(host.options());
    let options = RequestOptions {
        timeout: Some(ms(20)),
        retry_count: 1,
        retry_delay: Duration::from_secs(60),
        ..Default::default()
    };
    let waiting = {
        let session = session.clone();
        thread::spawn(move || session.request_with::<Packet>(&Packet::new(SILENT, b""), &options))
    };
    until("the request to arrive", || host.count(SILENT) == 1);
    thread::sleep(ms(100)); // the attempt has timed out
    let started = Instant::now();
    session.disconnect();
    session.connect_with_resume().unwrap();
    assert_eq!(waiting.join().unwrap().unwrap_err().code, StatusCode::Cancelled);
    assert!(started.elapsed() < WAIT);
    echo(&session, b"next");
    assert_eq!(host.count(SILENT), 1, "a cancelled request must not be sent again");
}

#[test]
fn disconnecting_cancels_requests_that_wait_for_a_reconnect() {
    let host = Host::start();
    let mut options = reconnecting(&host);
    options.reconnect_interval = Duration::from_secs(60);
    options.request_timeout = WAIT;
    let session = connected(options);
    host.drop_connections();
    until("the loss", || !session.is_connected());
    let waiting = {
        let session = session.clone();
        thread::spawn(move || session.request::<Packet>(&Packet::new(ECHO, b"")))
    };
    thread::sleep(ms(100));
    session.disconnect();
    assert_eq!(waiting.join().unwrap().unwrap_err().code, StatusCode::Cancelled);
}

#[test]
fn disconnecting_ends_a_proof_of_work() {
    let host = Host::start();
    host.behaviour.lock().unwrap().pow_difficulty = 60;
    let session = Session::new(host.options()).unwrap();
    let waiting = {
        let session = session.clone();
        thread::spawn(move || session.connect_with_resume())
    };
    until("the request for a puzzle", || host.count(ProtocolOpCode::SYSTEM_CONTROL.0) == 1);
    thread::sleep(ms(50));
    session.disconnect();
    let started = Instant::now();
    assert_eq!(waiting.join().unwrap().unwrap_err().code, StatusCode::Cancelled);
    assert!(started.elapsed() < WAIT);
}

#[test]
fn a_listener_removed_by_an_earlier_one_hears_nothing_more() {
    let host = Host::start();
    let session = connected(host.options());
    let second = Arc::new(std::sync::Mutex::new(None::<Subscription>));
    let remove = second.clone();
    let done = events(|tx| {
        session.on_opcode(PUSH, move |p| {
            remove.lock().unwrap().take();
            tx.send(p.payload[0]).unwrap();
        })
    });
    let calls = Arc::new(AtomicU32::new(0));
    let counter = calls.clone();
    *second.lock().unwrap() = Some(session.on_opcode(PUSH, move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    }));
    session.send(&Packet::new(PUSH_THREE, b"")).unwrap();
    (0..3).for_each(|i| assert_eq!(done.recv_timeout(WAIT).unwrap(), i));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}
