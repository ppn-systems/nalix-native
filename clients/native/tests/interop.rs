//! Runs against a real Nalix host: `tests/with-interop-host.sh cargo test --test interop`. Without
//! NALIX_INTEROP_TCP / NALIX_INTEROP_WS there is nothing to test and it passes.

use std::time::Duration;

use nalix::environment::random::secure_random;
use nalix::*;

const ECHO: u16 = 0x7201;
const WAIT: Duration = Duration::from_secs(5);

fn echo(session: &Session, data: &[u8]) {
    let payload = [&(data.len() as i32).to_le_bytes(), data].concat();
    let reply = session
        .request(&Packet::new(ECHO, payload.clone()), &RequestOptions::default())
        .unwrap_or_else(|e| panic!("echo of {} bytes: {e}", data.len()));
    assert!(reply.payload == payload, "echo of {} bytes differs", data.len());
}

fn exercise(url: &str) {
    let session = Session::new(SessionOptions::new(url)).unwrap();
    assert!(!session.connect_with_resume().unwrap().resumed);

    echo(&session, b"hello");
    for size in [600, 20_000, 100_000, 256 * 1024 - 4, 500_000] {
        echo(&session, &(0..size).map(|i| (i / 50) as u8).collect::<Vec<_>>());
        echo(&session, &(0..size / 32).flat_map(|_| secure_random::<32>().unwrap()).collect::<Vec<_>>());
    }
    session.ping(WAIT).unwrap();
    assert!(session.sync_time(WAIT).unwrap().offset_ms.abs() < 5000.0);

    session.rekey(WAIT).unwrap();
    echo(&session, b"new key");
    session.update_cipher(CipherSuiteType::SALSA20_POLY1305, WAIT).unwrap();
    echo(&session, b"new cipher");
    session.update_cipher(CipherSuiteType::CHACHA20_POLY1305, WAIT).unwrap();
    session.disconnect();

    let mut options = SessionOptions::new(url);
    options.allow_tofu = false;
    options.server_public_key = session.state().trusted_server_key().copied();
    let next = Session::with_state(options, session.state()).unwrap();
    assert_eq!(next.connect_with_resume().unwrap(), ConnectOutcome { resumed: true, reason: ProtocolReason::NONE });
    echo(&next, b"resumed");
    next.disconnect_gracefully(ProtocolReason::NONE);
}

#[test]
fn tcp() {
    if let Ok(url) = std::env::var("NALIX_INTEROP_TCP") {
        exercise(&url);
    }
}

#[test]
fn websocket() {
    if let Ok(url) = std::env::var("NALIX_INTEROP_WS") {
        exercise(&url);
    }
}
