//! Streams, channels and typed messages.

mod support;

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

/// Written like the types NxProto generates.
#[derive(Debug, Clone, Default, PartialEq)]
struct Count {
    value: u8,
}

impl Count {
    const OPCODE: u16 = COUNT;
    const MIN_SIZE: usize = 7;

    fn encode(&self, buf: &mut [u8]) -> std::result::Result<usize, String> {
        let target = buf.get_mut(..7).ok_or("too small")?;
        target.copy_from_slice(&[0, 0, 0, 0, 0, 0, self.value]);
        Ok(7)
    }

    fn decode(buf: &[u8]) -> std::result::Result<Self, String> {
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
    const MIN_SIZE: usize = 7;

    fn encode(&self, buf: &mut [u8]) -> std::result::Result<usize, String> {
        let size = 7 + self.text.len();
        let target = buf.get_mut(6..size).ok_or("too small")?;
        target[0] = self.is_end_of_stream.into();
        target[1..].copy_from_slice(self.text.as_bytes());
        Ok(size)
    }

    fn decode(buf: &[u8]) -> std::result::Result<Self, String> {
        let text = String::from_utf8(buf[7..].to_vec()).map_err(|e| e.to_string())?;
        Ok(Self { text, is_end_of_stream: buf[6] != 0 })
    }
}

packet_messages!(; stream: Text);

#[test]
fn a_stream_ends_after_its_last_packet_and_leaves_pushes_alone() {
    let host = Host::start();
    let session = connected(&host);
    let pushes = session.channel_opcode(PUSH, None);
    let mut stream = session.stream_until(&Packet::new(COUNT, [5]), &StreamOptions::default(), is(4)).unwrap();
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
                    let stream = session.stream_until(&request, &StreamOptions::default(), is(n * 10 - 1)).unwrap();
                    let reply = session.request::<Packet>(&Packet::new(ECHO, [n])).unwrap();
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
    let open = |opcode, options: &StreamOptions| {
        session.stream_until(&Packet::new(opcode, [1]), options, |_: &Packet| false).unwrap()
    };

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
    let channel = session.channel_opcode(PUSH, None);
    let other = session.clone();
    let hang_up = thread::spawn(move || other.send(&Packet::new(HANG_UP, b"")).unwrap());
    assert_eq!(stream.next().unwrap().unwrap_err().code, StatusCode::Unavailable);
    assert_eq!(channel.receive(None).unwrap_err().code, StatusCode::Unavailable);
    hang_up.join().unwrap();
    assert!(session.stream_until(&Packet::new(COUNT, [1]), &StreamOptions::default(), is(0)).is_err());
}

#[test]
fn collecting_repeats_a_stream_that_stalled() {
    let host = Host::start();
    let session = connected(&host);
    let request = Packet::new(STALLS_ONCE, b"");
    let options = CollectOptions { timeout: Some(ms(100)), max_attempts: 1, ..Default::default() };
    let error = session.collect_until(&request, &options, is(2)).unwrap_err();
    assert_eq!(error.code, StatusCode::DeadlineExceeded);

    let host = Host::start();
    let session = connected(&host);
    let options = CollectOptions { max_attempts: 2, ..options };
    assert_eq!(values(&session.collect_until(&request, &options, is(2)).unwrap()), [0, 1, 2]);
    assert_eq!(host.count(STALLS_ONCE), 2);
    // A refusal is final.
    assert!(session.collect_until(&Packet::new(REFUSED, b""), &options, is(2)).is_err());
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
    let bounded = session.channel_opcode(PUSH, Some(2));
    let all = session.channel_opcode(PUSH, None);
    session.request::<Packet>(&Packet::new(PUSH_THREE, b"")).unwrap();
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
    let waiting = thread::spawn(move || other.wait_for(|p: &Packet| p.opcode() == PUSH && p.payload == [2], WAIT));
    while !waiting.is_finished() {
        session.request::<Packet>(&Packet::new(PUSH_THREE, b"")).unwrap();
        thread::sleep(ms(5));
    }
    assert_eq!(waiting.join().unwrap().unwrap().payload, [2]);
    assert_eq!(session.wait_for(|_: &Packet| false, ms(10)).unwrap_err().code, StatusCode::DeadlineExceeded);

    let options = RequestOptions::default();
    let push =
        session.request_matching(&Packet::new(PUSH_THREE, b""), &options, |p: &Packet| p.payload == [1]).unwrap();
    assert_eq!(push.opcode(), PUSH);

    // A filter that panics matches nothing and leaves the session alone.
    let short = RequestOptions::with_timeout(ms(50));
    let error = session.request_matching(&Packet::new(ECHO, b""), &short, |_: &Packet| panic!("filter")).unwrap_err();
    assert_eq!(error.code, StatusCode::DeadlineExceeded);
    let other = session.clone();
    let waiting = thread::spawn(move || other.wait_for(|_: &Packet| panic!("filter"), ms(100)).unwrap_err().code);
    session.request::<Packet>(&Packet::new(PUSH_THREE, b"")).unwrap();
    assert_eq!(waiting.join().unwrap(), StatusCode::DeadlineExceeded);
    session.request::<Packet>(&Packet::new(ECHO, b"")).unwrap();

    session.disconnect();
    assert_eq!(session.wait_for(|_: &Packet| true, WAIT).unwrap_err().code, StatusCode::Unavailable);
}

#[test]
fn typed_messages() {
    let host = Host::start();
    let session = connected(&host);
    let text = |text: &str| Text { text: text.into(), is_end_of_stream: true };
    for message in [text(""), text("hello"), text(&"long".repeat(20_000))] {
        let reply: Text = session.request(&message).unwrap();
        assert_eq!(reply, message);
    }
    // Another type of reply does not count, as in the C# SDK.
    let short = RequestOptions::with_timeout(ms(50));
    let error = session.request_with::<Count>(&text("hello"), &short).unwrap_err();
    assert_eq!(error.code, StatusCode::DeadlineExceeded);

    let counts = |n: u8| (0..n).map(|value| Count { value }).collect::<Vec<_>>();
    let stream = session.stream::<Count>(&Count { value: 5 }).unwrap();
    assert_eq!(stream.collect::<Result<Vec<_>>>().unwrap(), counts(5));
    let collected: Vec<Count> = session.collect(&Count { value: 5 }).unwrap();
    assert_eq!(collected, counts(5));

    // What answers nothing reaches the subscribers, typed; what cannot be decoded reaches on_error.
    let (sender, messages) = channel();
    session.on(move |m: &Text| sender.send(m.text.clone()).unwrap()).detach();
    let (sender, errors) = channel();
    session.on_error(move |e| sender.send(e.code).unwrap()).detach();
    let queue = session.channel::<Text>(None);
    session.send(&text("push")).unwrap();
    assert_eq!(messages.recv_timeout(WAIT).unwrap(), "push");
    assert_eq!(queue.receive(Some(WAIT)).unwrap(), text("push"));
    session.send(&Packet::new(ECHO, [0, 0xFF])).unwrap();
    assert_eq!(errors.recv_timeout(WAIT).unwrap(), StatusCode::DataLoss);
    assert!(errors.try_recv().is_err(), "only one subscriber reads that type");
    assert_eq!(queue.receive(Some(WAIT)).unwrap_err().code, StatusCode::DataLoss);
}

/// Messages that carry one byte.
macro_rules! byte_message {
    ($name:ident, $opcode:expr) => {
        #[derive(Debug, PartialEq)]
        struct $name {
            value: u8,
        }

        impl $name {
            const OPCODE: u16 = $opcode;
            const MIN_SIZE: usize = 7;

            fn encode(&self, buf: &mut [u8]) -> std::result::Result<usize, String> {
                buf[..7].copy_from_slice(&[0, 0, 0, 0, 0, 0, self.value]);
                Ok(7)
            }

            fn decode(buf: &[u8]) -> std::result::Result<Self, String> {
                Ok(Self { value: buf[6] })
            }
        }

        packet_messages!($name);
    };
}

byte_message!(Pushed, PUSH);
byte_message!(Start, COMPOSITE);
byte_message!(Header, HEADER);
byte_message!(Item, ITEM);

impl StreamMessage for Item {
    fn is_end_of_stream(&self) -> bool {
        self.value == 2
    }
}

/// A message that can be neither encoded nor decoded.
#[derive(Debug)]
struct Broken;

impl Broken {
    const OPCODE: u16 = COUNT;
    const MIN_SIZE: usize = 6;

    fn encode(&self, _: &mut [u8]) -> std::result::Result<usize, String> {
        Err("no room".into())
    }

    fn decode(_: &[u8]) -> std::result::Result<Self, String> {
        Err("unknown layout".into())
    }
}

packet_messages!(Broken);

#[test]
fn messages_can_be_awaited_and_follow_a_header() {
    let host = Host::start();
    let session = connected(&host);
    let other = session.clone();
    let waiting = thread::spawn(move || other.wait_for(|m: &Pushed| m.value == 2, WAIT));
    while !waiting.is_finished() {
        session.request::<Packet>(&Packet::new(PUSH_THREE, b"")).unwrap();
        thread::sleep(ms(5));
    }
    assert_eq!(waiting.join().unwrap().unwrap(), Pushed { value: 2 });
    let nothing = session.wait_for(|_: &Pushed| false, ms(10)).unwrap_err();
    assert_eq!(nothing.code, StatusCode::DeadlineExceeded);

    let (header, items): (Header, Vec<Item>) = session.request_with_stream(&Start { value: 0 }, WAIT).unwrap();
    assert_eq!(header, Header { value: 7 });
    assert_eq!(items, [0, 1, 2].map(|value| Item { value }));
}

#[test]
fn messages_that_do_not_fit_are_refused() {
    let host = Host::start();
    let session = connected(&host);
    assert_eq!(session.send(&Broken).unwrap_err().code, StatusCode::InvalidArgument);
    assert_eq!(host.count(COUNT), 0, "nothing may be sent");
    assert_eq!(Broken::from_packet(Packet::new(ECHO, b"x")).unwrap_err().code, StatusCode::InvalidArgument);
    assert_eq!(Broken::from_packet(Packet::new(COUNT, b"x")).unwrap_err().code, StatusCode::DataLoss);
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
        .once_opcode(PUSH, move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
        })
        .detach();

    session.disconnect(); // was not connected
    session.connect_with_resume().unwrap();
    session.request::<Packet>(&Packet::new(PUSH_THREE, b"")).unwrap();
    session.wait_for(|p: &Packet| p.payload == [2], ms(50)).ok();
    host.drop_connections();
    assert_eq!(ends.recv_timeout(WAIT).unwrap(), StatusCode::Unavailable);
    session.connect_with_resume().unwrap();
    session.disconnect();
    assert_eq!(ends.recv_timeout(WAIT).unwrap(), StatusCode::Cancelled);
    assert!(ends.try_recv().is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

/// The last of the five packets of COUNT carries no item.
#[derive(Debug, PartialEq)]
struct Terminated {
    value: u8,
    is_end_of_stream: bool,
    is_terminator: bool,
}

impl Terminated {
    const OPCODE: u16 = COUNT;
    const MIN_SIZE: usize = 7;

    fn new(value: u8) -> Self {
        Self { value, is_end_of_stream: value == 4, is_terminator: value == 4 }
    }

    fn encode(&self, buf: &mut [u8]) -> std::result::Result<usize, String> {
        buf[6] = self.value;
        Ok(7)
    }

    fn decode(buf: &[u8]) -> std::result::Result<Self, String> {
        Ok(Self::new(buf[6]))
    }
}

/// Comes back as it was sent.
#[derive(Debug, PartialEq)]
struct Reflected {
    is_end_of_stream: bool,
    is_terminator: bool,
}

impl Reflected {
    const OPCODE: u16 = ECHO;
    const MIN_SIZE: usize = 8;

    fn encode(&self, buf: &mut [u8]) -> std::result::Result<usize, String> {
        buf[6..8].copy_from_slice(&[self.is_end_of_stream.into(), self.is_terminator.into()]);
        Ok(8)
    }

    fn decode(buf: &[u8]) -> std::result::Result<Self, String> {
        Ok(Self { is_end_of_stream: buf[6] != 0, is_terminator: buf[7] != 0 })
    }
}

/// The last ITEM behind a header.
#[derive(Debug, PartialEq)]
struct LastItem {
    is_end_of_stream: bool,
    is_terminator: bool,
}

impl LastItem {
    const OPCODE: u16 = ITEM;
    const MIN_SIZE: usize = 7;

    fn encode(&self, _: &mut [u8]) -> std::result::Result<usize, String> {
        Err("only received".into())
    }

    fn decode(buf: &[u8]) -> std::result::Result<Self, String> {
        Ok(Self { is_end_of_stream: buf[6] == 2, is_terminator: buf[6] == 2 })
    }
}

packet_messages!(; stream_terminated: Terminated, LastItem);

mod sections {
    use super::*;
    // Every section at once, as NxProto writes them.
    #[derive(Debug)]
    pub struct Plain;
    #[derive(Debug)]
    pub struct Streamed {
        pub is_end_of_stream: bool,
    }
    macro_rules! codec {
        ($name:ident, $value:expr) => {
            impl $name {
                const OPCODE: u16 = 0;
                const MIN_SIZE: usize = 6;
                fn encode(&self, _: &mut [u8]) -> std::result::Result<usize, String> {
                    Ok(6)
                }
                fn decode(_: &[u8]) -> std::result::Result<Self, String> {
                    Ok($value)
                }
            }
        };
    }
    codec!(Plain, Self);
    codec!(Streamed, Self { is_end_of_stream: true });
    packet_messages! {
        Plain,
        ; stream:
        Streamed,
        ; stream_terminated:
        Reflected,
    }
}

#[test]
fn collecting_leaves_out_a_terminator() {
    let host = Host::start();
    let session = connected(&host);
    let request = Terminated::new(5);
    let items: Vec<Terminated> = session.collect(&request).unwrap();
    assert_eq!(items, [0, 1, 2, 3].map(Terminated::new));
    let streamed = session.stream::<Terminated>(&request).unwrap().collect::<Result<Vec<_>>>().unwrap();
    assert_eq!(streamed, [0, 1, 2, 3, 4].map(Terminated::new), "a stream yields it");

    let empty = Reflected { is_end_of_stream: true, is_terminator: true };
    assert_eq!(session.collect::<Reflected>(&empty).unwrap(), []);
    let one = Reflected { is_end_of_stream: true, is_terminator: false };
    assert_eq!(session.collect::<Reflected>(&one).unwrap(), std::slice::from_ref(&one));

    let (_, items): (Header, Vec<LastItem>) = session.request_with_stream(&Start { value: 0 }, WAIT).unwrap();
    assert_eq!(items.len(), 2);

    assert!(!sections::Streamed { is_end_of_stream: true }.is_terminator());
    assert!(sections::Plain.to_packet().is_ok());
}

#[test]
fn a_waiting_reader_can_be_cancelled_without_the_session() {
    let host = Host::start();
    let session = connected(&host);
    let mut stream =
        session.stream_until(&Packet::new(SILENT, b""), &StreamOptions::default(), |_: &Packet| false).unwrap();
    let channel = session.channel_opcode(PUSH, None);
    let handles = [stream.cancel_handle(), channel.cancel_handle()];
    let readers = [
        thread::spawn(move || stream.next().unwrap().unwrap_err().code),
        thread::spawn(move || channel.receive(None).unwrap_err().code),
    ];
    thread::sleep(ms(20));
    handles.iter().for_each(CancelHandle::cancel);
    for reader in readers {
        assert_eq!(reader.join().unwrap(), StatusCode::Cancelled);
    }
    session.request::<Packet>(&Packet::new(ECHO, b"")).unwrap();

    // What has arrived is not read any more.
    let channel = session.channel_opcode(PUSH, None);
    let all = session.channel_opcode(PUSH, None);
    session.request::<Packet>(&Packet::new(PUSH_THREE, b"")).unwrap();
    (0..3).for_each(|_| drop(all.receive(Some(WAIT)).unwrap()));
    channel.cancel_handle().cancel();
    assert_eq!(channel.try_receive().unwrap_err().code, StatusCode::Cancelled);
}

#[test]
fn raw_calls_take_the_opcode_at_run_time() {
    let host = Host::start();
    let session = connected(&host);
    session.request::<Packet>(&Packet::new(PUSH_THREE, b"")).unwrap();
    let options = RequestOptions { timeout: Some(ms(100)), ..Default::default() };
    assert_eq!(session.request_opcode(&Packet::new(ECHO, [1]), ECHO, &options).unwrap().payload, [1]);
    let error = session.request_opcode(&Packet::new(ECHO, [1]), COUNT, &options).unwrap_err();
    assert_eq!(error.code, StatusCode::DeadlineExceeded);

    let request = Packet::new(COUNT, [3]);
    for opcode in [Some(COUNT), None] {
        let stream = session.stream_opcode(&request, opcode, &StreamOptions::default(), is(2)).unwrap();
        assert_eq!(values(&stream.collect::<Result<Vec<_>>>().unwrap()), [0, 1, 2]);
        let packets = session.collect_opcode(&request, opcode, &CollectOptions::default(), is(2)).unwrap();
        assert_eq!(values(&packets), [0, 1, 2]);
    }
}

#[test]
fn a_stream_goes_on_after_a_read_that_timed_out() {
    let host = Host::start();
    let session = connected(&host);
    let mut stream = session.stream_until(&Packet::new(COUNT, [2]), &StreamOptions::default(), is(2)).unwrap();
    assert_eq!(stream.next_timeout(WAIT).unwrap().unwrap().payload, [0]);
    assert_eq!(stream.next_timeout(WAIT).unwrap().unwrap().payload, [1]);
    for _ in 0..2 {
        assert_eq!(stream.next_timeout(ms(20)).unwrap_err().code, StatusCode::DeadlineExceeded);
    }
    stream.cancel_handle().cancel();
    assert_eq!(stream.next_timeout(WAIT).unwrap_err().code, StatusCode::Cancelled);
    assert_eq!(stream.next_timeout(WAIT).unwrap(), None);
}
