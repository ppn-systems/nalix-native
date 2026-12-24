//! Several threads around the authentication of one session.

mod support;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

use nalix::*;
use support::*;

const WAIT: Duration = Duration::from_secs(10);

fn echo(session: &Session) -> Result<Packet> {
    session.request(&Packet::new(ECHO, b"private"))
}

fn until(what: &str, condition: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        thread::sleep(Duration::from_millis(1));
    }
}

/// Runs `call` on several threads at the same time.
fn together<T: Send>(call: impl Fn() -> T + Sync) -> Vec<T> {
    let barrier = Barrier::new(6);
    let run = || {
        barrier.wait();
        call()
    };
    thread::scope(|scope| {
        let threads: Vec<_> = (0..6).map(|_| scope.spawn(run)).collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect()
    })
}

#[test]
fn threads_that_authenticate_at_once_share_one_handshake() {
    for _ in 0..20 {
        let host = Host::start();
        let session = Session::new(host.options()).unwrap();
        together(|| session.connect_with_resume()).into_iter().for_each(|outcome| _ = outcome.unwrap());
        echo(&session).unwrap();
        session.disconnect();
        together(|| session.connect_with_resume()).into_iter().for_each(|outcome| assert!(outcome.unwrap().resumed));
        echo(&session).unwrap();
        assert_eq!(host.count(ProtocolOpCode::SESSION_INIT.0), 1);
        assert_eq!(host.count(ProtocolOpCode::SESSION_SIGNAL.0), 1);

        // The same for the steps by themselves.
        let host = Host::start();
        let session = Session::new(host.options()).unwrap();
        session.connect().unwrap();
        let results: Vec<_> = together(|| session.handshake()).into_iter().map(Result::unwrap).collect();
        assert!(results.iter().all(|r| *r == results[0]), "{results:?}");
        assert_eq!(results[0].server_public_key, host.public_key);
        session.disconnect();
        session.connect().unwrap();
        assert_eq!(together(|| session.resume().unwrap()), [ProtocolReason::NONE; 6]);
        echo(&session).unwrap();
        assert_eq!(host.count(ProtocolOpCode::SESSION_INIT.0), 1);
        assert!(host.saw_no_plaintext());
    }
}

#[test]
fn requests_wait_until_the_application_has_authenticated_again() {
    let host = Host::start();
    let mut options = host.options();
    options.resume_timeout = Duration::from_millis(300);
    let session = Session::new(options).unwrap();
    session.connect_with_resume().unwrap();
    session.disconnect();

    host.behaviour.lock().unwrap().ignore_resume = true; // a slow one: the client falls back after resume_timeout
    let connecting = {
        let session = session.clone();
        thread::spawn(move || session.connect_with_resume())
    };
    until("the resume to arrive", || host.count(ProtocolOpCode::SESSION_SIGNAL.0) == 1);
    let refused = session.send(&Packet::new(ECHO, b"private")).unwrap_err();
    assert_eq!(refused.code, StatusCode::Unavailable);
    assert_eq!(echo(&session).unwrap().payload, b"private");
    assert!(!connecting.join().unwrap().unwrap().resumed);
    assert_eq!(host.count(ECHO), 1);
    assert!(host.saw_no_plaintext());
}

#[test]
fn a_connection_whose_authentication_failed_carries_no_requests() {
    let host = Host::start();
    host.behaviour.lock().unwrap().forge_finish_proof = true;
    let session = Session::new(host.options()).unwrap();
    assert_eq!(session.connect_with_resume().unwrap_err().code, StatusCode::Unauthenticated);
    assert!(session.is_connected());
    assert_eq!(echo(&session).unwrap_err().code, StatusCode::Unavailable);
    assert_eq!(session.send(&Packet::new(ECHO, b"private")).unwrap_err().code, StatusCode::Unavailable);
    assert_eq!(host.count(ECHO), 0);

    // On a new connection, for a host refuses a second handshake on the same one.
    host.behaviour.lock().unwrap().forge_finish_proof = false;
    assert!(!session.connect_with_resume().unwrap().resumed);
    echo(&session).unwrap();
    assert_eq!(host.connections(), 2);
}

/// An application may call connect_with_resume() only to be sure that it is connected.
#[test]
fn connecting_again_does_not_disturb_an_authenticated_session() {
    let host = Host::start();
    let session = Session::new(host.options()).unwrap();
    session.connect_with_resume().unwrap();
    let stop = AtomicBool::new(false);
    let result = thread::scope(|scope| {
        scope.spawn(|| {
            while !stop.load(Ordering::SeqCst) {
                assert!(session.connect_with_resume().unwrap().resumed);
            }
        });
        let result = (0..300).try_for_each(|_| {
            session.send(&Packet::new(SILENT, b"private"))?;
            session.ping(WAIT)?;
            echo(&session).map(drop)
        });
        stop.store(true, Ordering::SeqCst);
        result
    });
    result.unwrap();
}

#[test]
fn a_connect_that_is_disconnected_fails_with_cancelled_wherever_it_is() {
    let host = Host::start();
    for i in 0..400 {
        let session = Session::new(host.options()).unwrap();
        let begin = Barrier::new(2);
        let result = thread::scope(|scope| {
            let connecting = scope.spawn(|| {
                begin.wait();
                session.connect_with_resume()
            });
            begin.wait();
            thread::sleep(Duration::from_micros(i * 2));
            session.disconnect();
            connecting.join().unwrap()
        });
        if let Err(error) = result {
            assert_eq!(error.code, StatusCode::Cancelled, "attempt {i}: {}", error.message);
        }
    }
}

#[test]
fn a_plain_connection_is_not_bound_by_an_authentication_that_was_ended() {
    let host = Host::start();
    host.behaviour.lock().unwrap().ignore_handshake = true;
    for i in 1..=100 {
        let session = Session::new(host.options()).unwrap();
        thread::scope(|scope| {
            let ended = scope.spawn(|| session.connect_with_resume());
            until("the handshake to begin", || host.count(ProtocolOpCode::SESSION_INIT.0) == i);
            session.disconnect();
            session.connect().unwrap(); // the thread above may not be done yet
            assert_eq!(ended.join().unwrap().unwrap_err().code, StatusCode::Cancelled);
        });
        session.request::<Packet>(&Packet::new(ECHO, b"public")).unwrap();
    }
}

#[test]
fn a_key_callback_may_use_the_session_and_its_threads() {
    let host = Host::start();
    let (sender, receiver) = channel::<Session>();
    let receiver = std::sync::Mutex::new(receiver);
    let mut options = host.options();
    options.on_server_key_trusted = Some(Arc::new(move |_: &[u8; 32]| {
        let session = receiver.lock().unwrap().recv().unwrap();
        session.connect_with_resume().unwrap();
        thread::spawn(move || echo(&session).unwrap()).join().unwrap();
    }));
    let session = Session::new(options).unwrap();
    sender.send(session.clone()).unwrap();
    let started = Instant::now();
    session.connect_with_resume().unwrap();
    assert!(started.elapsed() < Duration::from_secs(4), "something waited for a timeout");
}

/// Recoveries, their hooks, connects of the application and disconnects at the same time must neither block each other
/// for good nor let anything out unencrypted.
#[test]
fn nobody_waits_for_ever() {
    let host = Host::start();
    let mut options = host.options();
    options.auto_reconnect = true;
    options.reconnect_interval = Duration::from_millis(1);
    options.resume_timeout = Duration::from_millis(200);
    options.connect_timeout = Duration::from_secs(5);
    let hook = |session: &Session| {
        session.connect_with_resume()?;
        echo(session).map(drop)
    };
    options.on_resumed = Some(Arc::new(hook));
    options.on_reauthenticate = Some(Arc::new(hook));
    let session = Session::new(options).unwrap();
    let stop = AtomicBool::new(false);
    let (done, finished) = channel();
    thread::scope(|scope| {
        for _ in 0..3 {
            let (session, stop, done) = (session.clone(), &stop, done.clone());
            scope.spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    let _ = session.connect_with_resume();
                    let _ = echo(&session);
                }
                done.send(()).unwrap();
            });
        }
        for i in 0..60 {
            thread::sleep(Duration::from_millis(5));
            host.behaviour.lock().unwrap().reject_resume = i % 3 == 0;
            if i % 10 == 9 {
                session.disconnect();
            } else {
                host.drop_connections();
            }
        }
        stop.store(true, Ordering::SeqCst);
        let ended = (0..3).all(|_| finished.recv_timeout(Duration::from_secs(20)).is_ok());
        if !ended {
            eprintln!("a thread is stuck");
            std::process::abort(); // the scope would wait for it
        }
    });
    session.connect_with_resume().unwrap();
    echo(&session).unwrap();
    assert!(host.saw_no_plaintext());
}
