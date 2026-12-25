//! The calls NxProto generates from the interface `IInterop` of tests/Nalix.InteropHost, against that host:
//! `tests/with-interop-host.sh cargo test --test services`. Without NALIX_INTEROP_TCP / NALIX_INTEROP_WS there is nothing
//! to test and it passes.

use std::time::Duration;

use nalix::{RequestOptions, Session, SessionOptions, StatusCode, StreamOptions};

#[path = "packets/packets.rs"]
mod packets;
#[path = "packets/packets_client.rs"]
mod packets_client;

use packets::{CountPacket, EchoPacket};
use packets_client::InteropClient;

const WAIT: Duration = Duration::from_secs(5);

fn calls(session: &Session) -> nalix::Result<()> {
    let interop = InteropClient(session);
    let hello = EchoPacket { data: b"hello".to_vec(), ..Default::default() };
    assert_eq!(interop.echo(&hello)?.data, b"hello");
    assert_eq!(interop.echo_with(&hello, &RequestOptions::with_timeout(WAIT))?.data, b"hello");
    let late = interop.echo_with(&hello, &RequestOptions::with_timeout(Duration::ZERO));
    assert_eq!(late.unwrap_err().code, StatusCode::DeadlineExceeded);

    let three = CountPacket { value: 3, ..Default::default() };
    let options = StreamOptions { inactivity_timeout: Some(WAIT), ..Default::default() };
    for stream in [interop.count(&three)?, interop.count_with(&three, &options)?] {
        let values: nalix::Result<Vec<i16>> = stream.map(|item| Ok(item?.value)).collect();
        assert_eq!(values?, [0, 1, 2]);
    }

    let echoes = session.channel::<EchoPacket>(None);
    interop.post(&hello)?;
    interop.post_with(&hello, true)?;
    for _ in 0..2 {
        assert_eq!(echoes.receive(Some(WAIT))?.data, b"hello");
    }
    Ok(())
}

#[test]
fn services_call_the_host() {
    for url in ["NALIX_INTEROP_TCP", "NALIX_INTEROP_WS"].iter().filter_map(|name| std::env::var(name).ok()) {
        let session = Session::new(SessionOptions::new(&url)).unwrap();
        session.connect_with_resume().unwrap();
        calls(&session).unwrap_or_else(|e| panic!("{url}: {e}"));
        session.disconnect();
    }
}
