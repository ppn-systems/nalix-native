//! Ending single calls with a `CancelToken`.

mod support;

use std::thread;
use std::time::{Duration, Instant};

use nalix::*;
use support::*;

const WAIT: Duration = Duration::from_secs(5);
const LONG: Duration = Duration::from_secs(60);

fn connected(options: SessionOptions) -> Session {
    let session = Session::new(options).unwrap();
    session.connect_with_resume().unwrap();
    session
}

fn echo(session: &Session) -> Result<Packet> {
    session.request(&Packet::new(ECHO, b"still here"))
}

/// Runs `call` and cancels it when it has waited for a while.
fn cancelled<T: Send>(session: &Session, what: &str, call: impl FnOnce(&Session) -> Result<T> + Send) {
    let token = CancelToken::new();
    let result = thread::scope(|scope| {
        let call = scope.spawn(|| call(&session.with_cancel(&token)).map(drop));
        thread::sleep(Duration::from_millis(100));
        assert!(!call.is_finished(), "{what} does not wait");
        let started = Instant::now();
        token.cancel();
        let result = call.join().unwrap();
        assert!(started.elapsed() < WAIT, "{what} took {:?}", started.elapsed());
        result
    });
    let error = result.unwrap_err();
    assert_eq!((error.code, error.details.reason), (StatusCode::Cancelled, ProtocolReason::CANCELLED), "{what}");
}

#[test]
fn whatever_waits_ends_and_the_session_goes_on() {
    let host = Host::start();
    let mut options = host.options();
    options.request_timeout = LONG;
    let session = connected(options);
    let silent = Packet::new(SILENT, b"");
    let other = {
        let session = session.clone();
        thread::spawn(move || {
            let options = RequestOptions { timeout: Some(Duration::from_millis(1500)), ..Default::default() };
            session.request_with::<Packet>(&Packet::new(SILENT, b""), &options)
        })
    };

    cancelled(&session, "a request", |s| s.request::<Packet>(&silent));
    cancelled(&session, "a pause before a retry", |s| {
        let timeout = Some(Duration::from_millis(1));
        let options = RequestOptions { timeout, retry_count: 1, retry_delay: LONG, ..Default::default() };
        s.request_with::<Packet>(&silent, &options)
    });
    cancelled(&session, "a stream", |s| {
        s.stream_until(&Packet::new(STALLS_ONCE, b""), &StreamOptions::default(), |_: &Packet| false)?
            .collect::<Result<Vec<Packet>>>()
    });
    cancelled(&session, "a collected stream", |s| {
        let options = CollectOptions { timeout: None, ..Default::default() };
        s.collect_until(&silent, &options, |_: &Packet| false)
    });
    cancelled(&session, "a composite reply", |s| s.request_with_streams(&silent, HEADER, &[], LONG));
    cancelled(&session, "waiting for a push", |s| s.wait_for(|_: &Packet| true, LONG));
    cancelled(&session, "a channel", |s| s.channel::<Packet>(None).receive(None));
    host.behaviour.lock().unwrap().ignore_pings = true;
    cancelled(&session, "a ping", |s| s.ping(LONG));

    assert_eq!(echo(&session).unwrap().payload, b"still here");
    let timed_out = other.join().unwrap().unwrap_err();
    assert_eq!(timed_out.code, StatusCode::DeadlineExceeded, "another request was cancelled too");
}

#[test]
fn a_cancelled_token_sends_nothing() {
    let host = Host::start();
    let session = connected(host.options());
    let token = CancelToken::new();
    let scoped = session.with_cancel(&token);
    echo(&scoped).unwrap();
    token.cancel();
    assert!(token.is_cancelled());
    assert_eq!(echo(&scoped).unwrap_err().code, StatusCode::Cancelled);
    let stream = scoped.stream_until(&Packet::new(COUNT, [3]), &StreamOptions::default(), |_: &Packet| false);
    assert_eq!(stream.err().unwrap().code, StatusCode::Cancelled);
    assert_eq!(scoped.ping(WAIT).unwrap_err().code, StatusCode::Cancelled);
    echo(&session).unwrap();
    assert_eq!((host.count(ECHO), host.count(COUNT)), (2, 0));
}

#[test]
fn waiting_for_a_reconnect_ends() {
    let host = Host::start();
    let mut options = host.options();
    options.auto_reconnect = true;
    options.reconnect_interval = LONG;
    options.request_timeout = LONG;
    let session = connected(options);
    host.drop_connections();
    while session.is_connected() {
        thread::sleep(Duration::from_millis(1));
    }
    cancelled(&session, "a request", echo);
    cancelled(&session, "waiting itself", |s| s.wait_until_ready(None));
    cancelled(&session, "connecting", |s| s.connect_with_resume());
}

#[test]
fn connecting_ends_in_every_phase() {
    // Accepts the connection but never answers the WebSocket handshake.
    let mute = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let session = Session::new(SessionOptions::new(format!("ws://{}/", mute.local_addr().unwrap()))).unwrap();
    cancelled(&session, "opening", |s| s.connect());
    assert_eq!(session.connectivity(), ConnectivityState::TransientFailure);

    let host = Host::start();
    let session = Session::new(host.options()).unwrap();
    host.behaviour.lock().unwrap().ignore_handshake = true;
    cancelled(&session, "the handshake", |s| s.connect_with_resume());
    *host.behaviour.lock().unwrap() = Behaviour { pow_difficulty: 60, ..Default::default() };
    cancelled(&session, "a proof of work", |s| s.connect_with_resume());

    *host.behaviour.lock().unwrap() = Behaviour::default();
    session.connect_with_resume().unwrap();
    session.disconnect();
    let mut options = host.options();
    options.resume_timeout = LONG;
    let session = Session::with_state(options, session.state()).unwrap();
    host.behaviour.lock().unwrap().ignore_resume = true;
    cancelled(&session, "a resume", |s| s.connect_with_resume());
}

/// Hosts refuse a second handshake on a connection, and the answer to a cancelled resume may still arrive.
#[test]
fn a_cancelled_connect_can_be_repeated_at_once() {
    let host = Host::start();
    let mut options = host.options();
    options.auto_reconnect = true; // a connection that is replaced is none that was lost
    let session = Session::new(options).unwrap();
    let (sender, lost) = std::sync::mpsc::channel();
    session.on_disconnected(move |e| sender.send(e.clone()).unwrap()).detach();

    host.behaviour.lock().unwrap().ignore_handshake = true;
    cancelled(&session, "the handshake", |s| s.connect_with_resume());
    host.behaviour.lock().unwrap().ignore_handshake = false;
    session.connect_with_resume().unwrap();
    echo(&session).unwrap();
    assert_eq!(lost.try_iter().count(), 0);

    session.disconnect();
    assert_eq!(lost.recv_timeout(WAIT).unwrap().code, StatusCode::Cancelled);
    host.behaviour.lock().unwrap().slow_resume = true;
    cancelled(&session, "a resume", |s| s.connect_with_resume());
    session.connect_with_resume().unwrap();
    thread::sleep(Duration::from_millis(50)); // for a host that ends the connection now
    echo(&session).unwrap();
    assert_eq!(lost.try_iter().count(), 0);
}

/// Until the host has made the switch, it could not decrypt what comes after the request.
#[test]
fn a_cancelled_rekey_still_holds_back_what_comes_after_it() {
    let host = Host::start();
    let session = connected(host.options());
    host.behaviour.lock().unwrap().slow_switch = true;
    cancelled(&session, "a rekey", |s| s.rekey(WAIT));
    host.behaviour.lock().unwrap().slow_switch = false;
    cancelled(&session, "a packet after a rekey", |s| s.send(&Packet::new(SILENT, b"")));
    let short = RequestOptions { timeout: Some(Duration::from_millis(1)), ..Default::default() };
    let error = session.request_with::<Packet>(&Packet::new(ECHO, b""), &short).unwrap_err();
    assert_eq!(error.code, StatusCode::DeadlineExceeded);
    assert_eq!(host.count(ECHO) + host.count(SILENT), 0);
    echo(&session).unwrap();
    session.rekey(WAIT).unwrap();
    echo(&session).unwrap();
}

#[test]
fn a_filter_that_cancels_its_own_wait_does_not_hang_the_session() {
    let host = Host::start();
    let session = connected(host.options());
    let token = CancelToken::new();
    let waiting = {
        let (session, token) = (session.with_cancel(&token), token.clone());
        thread::spawn(move || {
            let matches = move |_: &Packet| {
                token.cancel();
                false
            };
            session.wait_for(matches, LONG).unwrap_err().code
        })
    };
    while !token.is_cancelled() {
        // Not with a request, whose reply would never come if the thread that reads were stuck.
        session.send(&Packet::new(PUSH_THREE, b"")).unwrap();
        thread::sleep(Duration::from_millis(1));
    }
    let deadline = Instant::now() + WAIT;
    while !waiting.is_finished() {
        assert!(Instant::now() < deadline, "the session is stuck");
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(waiting.join().unwrap(), StatusCode::Cancelled);
    echo(&session).unwrap();
}
