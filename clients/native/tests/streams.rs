//! Streams, channels and typed messages.

mod support;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use nalix::*;
use support::*;

const WAIT: Duration = Duration::from_secs(5);

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn connected(host: &Host) -> Session {
    let session = Session::new(host.options()).unwrap();
    session.connect_with_resume().unwrap();
    session
}

fn is(value: u8) -> impl Fn(&Packet) -> bool + Send + Sync + Copy + 'static {
    move |p| p.payload[0] == value
}

fn values(packets: &[Packet]) -> Vec<u8> {
    packets.iter().map(|p| p.payload[0]).collect()
}

/// Written like the types NXProto generates.
#[derive(Debug, Clone, Default, PartialEq)]
struct Count {
    value: u8,
}

impl Count {
    const OPCODE: u16 = COUNT;
    const FIXED_SIZE: usize = 7;

    fn serialize(&self, buf: &mut [u8]) -> std::result::Result<usize, String> {
        let target = buf.get_mut(..7).ok_or("too small")?;
        target.copy_from_slice(&[0, 0, 0, 0, 0, 0, self.value]);
        Ok(7)
    }

    fn deserialize(buf: &[u8]) -> std::result::Result<Self, String> {
        buf.get(6).map(|v| Self { value: *v }).ok_or("too small".into())
    }
}

packet_messages!(Count);

impl StreamMessage for Count {
    fn is_end_of_stream(&self) -> bool {
        self.value == 4
    }
}

/// A string of any length, and an is_end_of_stream field as in a generated type.
#[derive(Debug, PartialEq)]
struct Text {
    text: String,
    is_end_of_stream: bool,
}

impl Text {
    const OPCODE: u16 = ECHO;
    const FIXED_SIZE: usize = 7;

    fn serialize(&self, buf: &mut [u8]) -> std::result::Result<usize, String> {
        let size = 7 + self.text.len();
        let target = buf.get_mut(6..size).ok_or("too small")?;
        target[0] = self.is_end_of_stream.into();
        target[1..].copy_from_slice(self.text.as_bytes());
        Ok(size)
    }

    fn deserialize(buf: &[u8]) -> std::result::Result<Self, String> {
        let text = String::from_utf8(buf[7..].to_vec()).map_err(|e| e.to_string())?;
        Ok(Self { text, is_end_of_stream: buf[6] != 0 })
    }
}

stream_messages!(Text);

#[test]
fn a_stream_ends_after_its_last_packet_and_leaves_pushes_alone() {
    let host = Host::start();
    let session = connected(&host);
    let pushes = session.channel(PUSH, None);
    let mut stream = session.stream(&Packet::new(COUNT, [5]), &StreamOptions::default(), is(4)).unwrap();
    let packets: Vec<_> = stream.by_ref().collect::<Result<_>>().unwrap();
    assert_eq!(values(&packets), [0, 1, 2, 3, 4]);
    assert!(stream.next().is_none());
    assert_eq!(pushes.receive(Some(WAIT)).unwrap().payload, [9]);
    assert_eq!(pushes.try_receive().unwrap(), None);
}

#[test]
fn parallel_streams_and_requests_do_not_mix() {
    let host = Host::start();
    let session = connected(&host);
    let threads: Vec<_> = (1..=8u8)
        .map(|n| {
            let session = session.clone();
            thread::spawn(move || {
                for _ in 0..20 {
                    let request = Packet::new(COUNT, [n * 10]);
                    let stream = session.stream(&request, &StreamOptions::default(), is(n * 10 - 1)).unwrap();
                    let reply = session.request(&Packet::new(ECHO, [n]), &RequestOptions::default()).unwrap();
                    assert_eq!(reply.payload, [n]);
                    assert_eq!(values(&stream.collect::<Result<Vec<_>>>().unwrap()), (0..n * 10).collect::<Vec<_>>());
                }
            })
        })
        .collect();
    threads.into_iter().for_each(|t| t.join().unwrap());
}

#[test]
fn streams_fail_with_the_reason() {
    let host = Host::start();
    let session = connected(&host);
    let open = |opcode, options: &StreamOptions| session.stream(&Packet::new(opcode, [1]), options, |_| false).unwrap();

    let quiet = StreamOptions { inactivity_timeout: Some(ms(50)), ..Default::default() };
    let mut stream = open(COUNT, &quiet);
    assert_eq!(stream.next().unwrap().unwrap().payload, [0]);
    thread::sleep(ms(80)); // the reader's own time does not count
    let started = Instant::now();
    assert_eq!(stream.next().unwrap().unwrap_err().code, StatusCode::DeadlineExceeded);
    assert!(started.elapsed() >= ms(45));
    assert!(stream.next().is_none());

    let refusal = open(REFUSED, &StreamOptions::default()).next().unwrap().unwrap_err();
    assert_eq!((refusal.code, refusal.details.reason), (StatusCode::PermissionDenied, ProtocolReason::FORBIDDEN));
    let corrupt = open(CORRUPT, &StreamOptions::default()).next().unwrap().unwrap_err();
    assert_eq!(corrupt.code, StatusCode::Unauthenticated);

    let mut stream = open(SILENT, &StreamOptions::default());
    let channel = session.channel(PUSH, None);
    let other = session.clone();
    let hang_up = thread::spawn(move || other.send(&Packet::new(HANG_UP, b"")).unwrap());
    assert_eq!(stream.next().unwrap().unwrap_err().code, StatusCode::Unavailable);
    assert_eq!(channel.receive(None).unwrap_err().code, StatusCode::Unavailable);
    hang_up.join().unwrap();
    assert!(session.stream(&Packet::new(COUNT, [1]), &StreamOptions::default(), is(0)).is_err());
}

#[test]
fn collecting_repeats_a_stream_that_stalled() {
    let host = Host::start();
    let session = connected(&host);
    let request = Packet::new(STALLS_ONCE, b"");
    let options = CollectOptions { timeout: Some(ms(100)), max_attempts: 1, ..Default::default() };
    let error = session.collect_stream(&request, &options, is(2)).unwrap_err();
    assert_eq!(error.code, StatusCode::DeadlineExceeded);

    let host = Host::start();
    let session = connected(&host);
    let options = CollectOptions { max_attempts: 2, ..options };
    assert_eq!(values(&session.collect_stream(&request, &options, is(2)).unwrap()), [0, 1, 2]);
    assert_eq!(host.count(STALLS_ONCE), 2);
    // A refusal is final.
    assert!(session.collect_stream(&Packet::new(REFUSED, b""), &options, is(2)).is_err());
    assert_eq!(host.count(REFUSED), 1);
}

#[test]
fn a_reply_may_have_a_header_and_several_streams() {
    let host = Host::start();
    let session = connected(&host);
    let parts = [StreamPart { opcode: ITEM, is_end: &is(2) }, StreamPart { opcode: COUNT, is_end: &is(1) }];
    let (header, items) = session.request_with_streams(&Packet::new(COMPOSITE, b""), HEADER, &parts, WAIT).unwrap();
    assert_eq!(header.payload, [7]);
    assert_eq!(items.iter().map(|i| values(i)).collect::<Vec<_>>(), [vec![0, 1, 2], vec![0, 1]]);

    let never = [StreamPart { opcode: ITEM, is_end: &|_| false }];
    let error = session.request_with_streams(&Packet::new(COMPOSITE, b""), HEADER, &never, ms(50)).unwrap_err();
    assert_eq!(error.code, StatusCode::DeadlineExceeded);
}

#[test]
fn a_bounded_channel_drops_the_oldest_and_ends_with_the_session() {
    let host = Host::start();
    let session = connected(&host);
    let bounded = session.channel(PUSH, Some(2));
    let all = session.channel(PUSH, None);
    session.request(&Packet::new(PUSH_THREE, b""), &RequestOptions::default()).unwrap();
    for i in 0..3 {
        assert_eq!(all.receive(Some(WAIT)).unwrap().payload, [i]);
    }
    assert_eq!(bounded.receive(None).unwrap().payload, [1]);
    assert_eq!(bounded.try_receive().unwrap().unwrap().payload, [2]);
    assert_eq!(all.receive(Some(ms(10))).unwrap_err().code, StatusCode::DeadlineExceeded);
    let reader = thread::spawn(move || all.receive(None).unwrap_err().code);
    drop(session);
    assert_eq!(reader.join().unwrap(), StatusCode::Cancelled);
}

#[test]
fn waiting_for_a_push_and_matching_replies_by_content() {
    let host = Host::start();
    let session = connected(&host);
    let other = session.clone();
    let waiting = thread::spawn(move || other.wait_for(|p| p.opcode() == PUSH && p.payload == [2], WAIT));
    while !waiting.is_finished() {
        session.request(&Packet::new(PUSH_THREE, b""), &RequestOptions::default()).unwrap();
        thread::sleep(ms(5));
    }
    assert_eq!(waiting.join().unwrap().unwrap().payload, [2]);
    assert_eq!(session.wait_for(|_| false, ms(10)).unwrap_err().code, StatusCode::DeadlineExceeded);

    let options = RequestOptions::default();
    let push = session.request_matching(&Packet::new(PUSH_THREE, b""), &options, |p| p.payload == [1]).unwrap();
    assert_eq!(push.opcode(), PUSH);

    // A filter that panics matches nothing and leaves the session alone.
    let short = RequestOptions::with_timeout(ms(50));
    let error = session.request_matching(&Packet::new(ECHO, b""), &short, |_| panic!("filter")).unwrap_err();
    assert_eq!(error.code, StatusCode::DeadlineExceeded);
    let other = session.clone();
    let waiting = thread::spawn(move || other.wait_for(|_| panic!("filter"), ms(100)).unwrap_err().code);
    session.request(&Packet::new(PUSH_THREE, b""), &options).unwrap();
    assert_eq!(waiting.join().unwrap(), StatusCode::DeadlineExceeded);
    session.request(&Packet::new(ECHO, b""), &options).unwrap();

    session.disconnect();
    assert_eq!(session.wait_for(|_| true, WAIT).unwrap_err().code, StatusCode::Unavailable);
}

#[test]
fn typed_messages() {
    let host = Host::start();
    let session = connected(&host);
    let text = |text: &str| Text { text: text.into(), is_end_of_stream: true };
    let options = RequestOptions::default();
    for message in [text(""), text("hello"), text(&"long".repeat(20_000))] {
        let reply: Text = session.request_message(&message, &options).unwrap();
        assert_eq!(reply, message);
    }
    // Another type of reply does not count, as in the C# SDK.
    let short = RequestOptions::with_timeout(ms(50));
    let error = session.request_message::<Count>(&text("hello"), &short).unwrap_err();
    assert_eq!(error.code, StatusCode::DeadlineExceeded);

    let counts = |n: u8| (0..n).map(|value| Count { value }).collect::<Vec<_>>();
    let stream = session.stream_messages::<Count>(&Count { value: 5 }, &StreamOptions::default()).unwrap();
    assert_eq!(stream.collect::<Result<Vec<_>>>().unwrap(), counts(5));
    let collected: Vec<Count> = session.collect_messages(&Count { value: 5 }, &CollectOptions::default()).unwrap();
    assert_eq!(collected, counts(5));

    // What answers nothing reaches the subscribers, typed; what cannot be decoded reaches on_error.
    let (sender, messages) = channel();
    session.on_message::<Text>(move |m| sender.send(m.text.clone()).unwrap()).detach();
    let (sender, errors) = channel();
    session.on_error(move |e| sender.send(e.code).unwrap()).detach();
    let queue = session.message_channel::<Text>(None);
    session.send_message(&text("push")).unwrap();
    assert_eq!(messages.recv_timeout(WAIT).unwrap(), "push");
    assert_eq!(queue.receive(Some(WAIT)).unwrap(), text("push"));
    session.send(&Packet::new(ECHO, [0, 0xFF])).unwrap();
    assert_eq!(errors.recv_timeout(WAIT).unwrap(), StatusCode::DataLoss);
    assert_eq!(queue.receive(Some(WAIT)).unwrap_err().code, StatusCode::DataLoss);
}

#[test]
fn every_connection_ends_with_one_event() {
    let host = Host::start();
    let session = Session::new(host.options()).unwrap();
    let (sender, ends) = channel();
    session.on_disconnected(move |e| sender.send(e.code).unwrap()).detach();
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    session
        .once(PUSH, move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
        })
        .detach();

    session.disconnect(); // was not connected
    session.connect_with_resume().unwrap();
    session.request(&Packet::new(PUSH_THREE, b""), &RequestOptions::default()).unwrap();
    session.wait_for(|p| p.payload == [2], ms(50)).ok();
    host.drop_connections();
    assert_eq!(ends.recv_timeout(WAIT).unwrap(), StatusCode::Unavailable);
    session.connect_with_resume().unwrap();
    session.disconnect();
    assert_eq!(ends.recv_timeout(WAIT).unwrap(), StatusCode::Cancelled);
    assert!(ends.try_recv().is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

/// Answers WebSocket upgrades with `subprotocol`, or without one, and reports what was requested.
fn websocket_host(subprotocol: Option<&'static str>) -> (String, std::sync::mpsc::Receiver<Option<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("ws://{}/ws/", listener.local_addr().unwrap());
    let (sender, requested) = channel();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            let request = String::from_utf8(request).unwrap();
            let header = |name: &str| {
                let line = request.lines().find(|l| l.to_lowercase().starts_with(name))?;
                Some(line.split_once(':')?.1.trim().to_owned())
            };
            assert!(request.starts_with("GET /ws/ "));
            let accept = tungstenite::handshake::derive_accept_key(header("sec-websocket-key").unwrap().as_bytes());
            let protocol = subprotocol.map_or(String::new(), |p| format!("Sec-WebSocket-Protocol: {p}\r\n"));
            let _ = sender.send(header("sec-websocket-protocol"));
            write!(
                stream,
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
                 Sec-WebSocket-Accept: {accept}\r\n{protocol}\r\n"
            )
            .unwrap();
            thread::spawn(move || while stream.read(&mut [0; 64]).is_ok_and(|n| n > 0) {});
        }
    });
    (url, requested)
}

#[test]
fn websocket_subprotocol_is_negotiated_or_done_without() {
    let nalix = || Some("nalix.v1".to_owned());
    let (url, requested) = websocket_host(Some("nalix.v1"));
    let session = Session::new(SessionOptions::new(url)).unwrap();
    session.connect().unwrap();
    assert!(session.is_connected());
    assert_eq!(requested.try_iter().collect::<Vec<_>>(), [nalix()]);

    let (url, requested) = websocket_host(None);
    let mut options = SessionOptions::new(url);
    Session::new(options.clone()).unwrap().connect().unwrap();
    assert_eq!(requested.try_iter().collect::<Vec<_>>(), [nalix(), None]);
    options.subprotocol = None;
    Session::new(options).unwrap().connect().unwrap();
    assert_eq!(requested.try_iter().collect::<Vec<_>>(), [None]);

    let (url, _requested) = websocket_host(Some("other"));
    let error = Session::new(SessionOptions::new(url)).unwrap().connect().unwrap_err();
    assert_eq!(error.details.reason, ProtocolReason::PROTOCOL_ERROR);
}
