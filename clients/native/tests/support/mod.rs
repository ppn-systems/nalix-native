//! A small Nalix host over TCP for the failure cases a real host does not produce on demand. The happy path is also
//! tested against a real one, see `interop.rs`.

#![allow(dead_code)] // no test file uses all of it

use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use nalix::codec::protocol_frames::{
    ControlMessage, Directive, ProofOfWorkChallenge, ResumeMessage, ResumeStage, TimeSync,
};
use nalix::codec::security::handshake_x25519 as schedule;
use nalix::codec::security::proof_of_work;
use nalix::codec::security::session_resume_proof::{current_window, request_proof, response_proof};
use nalix::codec::transforms::frame_pipeline::{decode, encode, Encryption};
use nalix::environment::fragments::{split, FragmentAssembler, MAX_CHUNK_SIZE};
use nalix::environment::random::secure_random;
use nalix::*;
use x25519_dalek::{PublicKey, StaticSecret};

pub const ECHO: u16 = 0x0300;
/// Refused once with RATE_LIMITED / RETRY and a wait of 30 ms, then echoed.
pub const BUSY_ONCE: u16 = 0x0301;
/// Never answered.
pub const SILENT: u16 = 0x0302;
/// Drops the connection.
pub const HANG_UP: u16 = 0x0303;
/// Answered by an echo and three pushes with opcode PUSH.
pub const PUSH_THREE: u16 = 0x0304;
/// The answer arrives twice, byte for byte.
pub const REPLAY: u16 = 0x0305;
/// The answer is corrupted on the way.
pub const CORRUPT: u16 = 0x0306;
pub const PUSH: u16 = 0x0400;
/// Answered by as many packets as the first payload byte says, numbered from 0, then a PUSH.
pub const COUNT: u16 = 0x0307;
/// Answered by COUNT 0, a HEADER, ITEM 0 1 2 and COUNT 1.
pub const COMPOSITE: u16 = 0x0308;
pub const HEADER: u16 = 0x0309;
pub const ITEM: u16 = 0x030A;
/// Refused without a chance to retry.
pub const REFUSED: u16 = 0x030B;
/// Never completed the first time: one packet, then silence. Afterwards as COUNT 3.
pub const STALLS_ONCE: u16 = 0x030C;

/// Where an encrypted frame says which cipher it uses.
const SUITE_AT: usize = 6 + 5;

#[derive(Default)]
pub struct Behaviour {
    pub pow_difficulty: u8,
    pub forge_finish_proof: bool,
    pub zero_ephemeral_key: bool,
    pub reject_resume: bool,
    /// Answers a resume with the proof the client sent, as an attacker without the key could.
    pub reflect_resume_proof: bool,
    pub ignore_pings: bool,
    pub ignore_resume: bool,
    /// Answers a resume only after 400 ms.
    pub slow_resume: bool,
    /// Never answers SESSION_INIT.
    pub ignore_handshake: bool,
    /// Drops the next connection that sends SESSION_PROOF.
    pub drop_at_proof: bool,
    /// Drops a connection that tries to resume.
    pub drop_at_resume: bool,
    /// Answers a time sync with a time before 1970.
    pub broken_clock: bool,
    /// Takes a second for a switch of key or cipher.
    pub slow_switch: bool,
    /// Drops the next connection that asks for a switch of key or cipher.
    pub drop_at_switch: bool,
}

pub struct Host {
    pub address: String,
    pub public_key: [u8; 32],
    pub behaviour: Arc<Mutex<Behaviour>>,
    pub seen: Arc<Mutex<Vec<u16>>>,
    /// The headers of the same packets as they came in.
    pub headers: Arc<Mutex<Vec<PacketHeader>>>,
    shared: Arc<Shared>,
}

struct Shared {
    secret: StaticSecret,
    behaviour: Arc<Mutex<Behaviour>>,
    seen: Arc<Mutex<Vec<u16>>>,
    headers: Arc<Mutex<Vec<PacketHeader>>>,
    /// The one session this host remembers, with its counters.
    session: Mutex<Crypto>,
    streams: Mutex<Vec<TcpStream>>,
    refused: Mutex<HashSet<u16>>,
    open: AtomicUsize,
}

#[derive(Clone, Default)]
struct Crypto {
    key: Option<[u8; 32]>,
    token: u64,
    sequence: u32,
    suite: CipherSuiteType,
}

impl Host {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let secret = StaticSecret::from(secure_random::<32>().unwrap());
        let shared = Arc::new(Shared {
            secret,
            behaviour: Arc::default(),
            seen: Arc::default(),
            headers: Arc::default(),
            session: Mutex::default(),
            streams: Mutex::default(),
            refused: Mutex::default(),
            open: AtomicUsize::new(0),
        });
        let host = Self {
            address: format!("tcp://{}", listener.local_addr().unwrap()),
            public_key: PublicKey::from(&shared.secret).to_bytes(),
            behaviour: shared.behaviour.clone(),
            seen: shared.seen.clone(),
            headers: shared.headers.clone(),
            shared: shared.clone(),
        };
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                shared.streams.lock().unwrap().push(stream.try_clone().unwrap());
                let shared = shared.clone();
                shared.open.fetch_add(1, Ordering::SeqCst);
                thread::spawn(move || {
                    stream.set_nodelay(true).unwrap();
                    let socket = stream.try_clone().unwrap();
                    Peer::new(shared.clone(), stream).serve();
                    let _ = socket.shutdown(Shutdown::Both);
                    shared.open.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        host
    }

    pub fn options(&self) -> SessionOptions {
        SessionOptions::new(&self.address)
    }

    pub fn drop_connections(&self) {
        for stream in self.shared.streams.lock().unwrap().drain(..) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    pub fn connections(&self) -> usize {
        self.shared.streams.lock().unwrap().len()
    }

    /// Connections the client has not ended.
    pub fn open_peers(&self) -> usize {
        self.shared.open.load(Ordering::SeqCst)
    }

    /// Whether every packet of the application was encrypted.
    pub fn saw_no_plaintext(&self) -> bool {
        self.headers.lock().unwrap().iter().all(|h| h.opcode < 0x0100 || h.flags & flags::ENCRYPTED != 0)
    }

    pub fn count(&self, opcode: u16) -> usize {
        self.seen.lock().unwrap().iter().filter(|o| **o == opcode).count()
    }
}

struct Peer {
    shared: Arc<Shared>,
    stream: TcpStream,
    crypto: Crypto,
    pow: Option<ProofOfWorkChallenge>,
    /// Whether a handshake has begun. As a Nalix host this one refuses a second one.
    began: bool,
    pending: Option<([u8; 32], [u8; 32], [u8; 32])>,
}

impl Peer {
    fn new(shared: Arc<Shared>, stream: TcpStream) -> Self {
        Self { shared, stream, crypto: Crypto::default(), pow: None, began: false, pending: None }
    }

    fn serve(mut self) {
        let mut assembler = FragmentAssembler::new(1 << 24);
        loop {
            let mut size = [0u8; 2];
            if self.stream.read_exact(&mut size).is_err() {
                return;
            }
            let mut frame = vec![0u8; usize::from(u16::from_le_bytes(size)) - 2];
            if self.stream.read_exact(&mut frame).is_err() {
                return;
            }
            if let Some(whole) = assembler.add(frame).unwrap() {
                let (packet, _) =
                    decode(&whole, self.crypto.key.as_ref()).expect("the host must understand the client");
                let header = PacketHeader::decode(&whole).unwrap();
                if header.flags & flags::ENCRYPTED != 0 {
                    assert_eq!(whole[SUITE_AT], self.crypto.suite.0, "the client uses another cipher");
                }
                self.shared.headers.lock().unwrap().push(header);
                self.shared.seen.lock().unwrap().push(packet.opcode());
                self.handle(packet);
            }
        }
    }

    fn encode(&mut self, request: &Packet, opcode: u16, payload: &[u8], encrypted: bool) -> Vec<u8> {
        let packet = Packet::new(opcode, payload).with_sequence_id(request.header.sequence_id);
        let key = self.crypto.key;
        let encryption = key.as_ref().filter(|_| encrypted).map(|key| {
            self.crypto.sequence += 1;
            Encryption { key, suite: self.crypto.suite, sequence: self.crypto.sequence }
        });
        encode(&packet, Some(512), encryption).unwrap()
    }

    fn write(&mut self, frame: &[u8]) {
        let chunks = if frame.len() < MAX_CHUNK_SIZE { vec![frame.to_vec()] } else { split(frame, 1) };
        for chunk in chunks {
            let _ = self.stream.write_all(&(chunk.len() as u16 + 2).to_le_bytes());
            let _ = self.stream.write_all(&chunk);
        }
    }

    fn reply(&mut self, request: &Packet, opcode: u16, payload: &[u8], encrypted: bool) {
        let frame = self.encode(request, opcode, payload, encrypted);
        self.write(&frame);
    }

    fn handle(&mut self, p: Packet) {
        match ProtocolOpCode(p.opcode()) {
            ProtocolOpCode::SESSION_INIT => self.challenge(&p),
            ProtocolOpCode::SESSION_PROOF => self.establish(&p),
            ProtocolOpCode::SESSION_SIGNAL => self.resume(&p),
            ProtocolOpCode::SYSTEM_CONTROL => self.control(&p),
            ProtocolOpCode::POW_PROOF => {
                let challenge = self.pow.take().unwrap();
                let solution = i64::from_le_bytes(p.payload[73..81].try_into().unwrap());
                assert!(proof_of_work::verify(&challenge, solution));
                self.shared.behaviour.lock().unwrap().pow_difficulty = 0;
            }
            ProtocolOpCode::SYSTEM_TIMESYNC => {
                if self.shared.behaviour.lock().unwrap().ignore_pings {
                    return;
                }
                let mut message = TimeSync::from_packet(&p).unwrap();
                message.control_type = match message.control_type {
                    ControlType::PING => ControlType::PONG,
                    _ => ControlType::TIMESYNCRESPONSE,
                };
                message.unix_ms += 60_000;
                if self.shared.behaviour.lock().unwrap().broken_clock {
                    message.unix_ms = -1;
                }
                self.reply(&p, p.opcode(), &message.to_packet().payload, false);
            }
            _ => self.application(&p),
        }
        self.remember();
    }

    fn remember(&self) {
        if self.crypto.token != 0 {
            *self.shared.session.lock().unwrap() = self.crypto.clone();
        }
    }

    fn application(&mut self, p: &Packet) {
        let encrypted = self.crypto.key.is_some();
        match p.opcode() {
            SILENT => {}
            HANG_UP => drop(self.stream.shutdown(Shutdown::Both)),
            BUSY_ONCE if self.shared.refused.lock().unwrap().insert(p.header.sequence_id) => {
                let directive = Directive {
                    control_type: ControlType::FAIL,
                    reason: ProtocolReason::RATE_LIMITED,
                    advice: ProtocolAdvice::RETRY,
                    flags: ControlFlags::IS_TRANSIENT,
                    arg0: 0,
                    arg1: 30,
                    arg2: 4,
                };
                self.reply(p, ProtocolOpCode::SYSTEM_DIRECTIVE.0, &directive.to_payload(), encrypted);
            }
            COUNT => {
                (0..p.payload[0]).for_each(|i| self.reply(p, COUNT, &[i], encrypted));
                self.reply(&Packet::default(), PUSH, &[9], encrypted);
            }
            STALLS_ONCE => {
                let first = self.shared.refused.lock().unwrap().insert(0);
                (0..if first { 1 } else { 3 }).for_each(|i| self.reply(p, STALLS_ONCE, &[i], encrypted));
            }
            COMPOSITE => {
                for (opcode, value) in [(COUNT, 0), (HEADER, 7), (ITEM, 0), (ITEM, 1), (ITEM, 2), (COUNT, 1)] {
                    self.reply(p, opcode, &[value], encrypted);
                }
            }
            REFUSED => {
                let directive = Directive {
                    control_type: ControlType::FAIL,
                    reason: ProtocolReason::FORBIDDEN,
                    advice: ProtocolAdvice::DO_NOT_RETRY,
                    flags: ControlFlags::NONE,
                    arg0: u32::from(REFUSED),
                    arg1: 0,
                    arg2: 0,
                };
                self.reply(p, ProtocolOpCode::SYSTEM_DIRECTIVE.0, &directive.to_payload(), encrypted);
            }
            REPLAY => {
                let frame = self.encode(p, REPLAY, &p.payload, encrypted);
                self.write(&frame);
                self.write(&frame);
            }
            CORRUPT => {
                let mut frame = self.encode(p, CORRUPT, &p.payload, encrypted);
                *frame.last_mut().unwrap() ^= 1;
                self.write(&frame);
            }
            opcode => {
                self.reply(p, opcode, &p.payload, encrypted);
                if opcode == PUSH_THREE {
                    for i in 0..3 {
                        let push = Packet::new(PUSH, [i]);
                        self.reply(&push, PUSH, &push.payload, encrypted);
                    }
                }
            }
        }
    }

    fn control(&mut self, p: &Packet) {
        let message = ControlMessage::from_packet(p).unwrap();
        let control = |t| ControlMessage::new(t, ProtocolReason::NONE).to_packet().payload;
        let opcode = p.opcode();
        match message.control_type {
            ControlType::PUBLIC_KEY_REQUEST => {
                let key = PublicKey::from(&self.shared.secret).to_bytes();
                self.reply(p, ProtocolOpCode::SESSION_TOFU.0, &key, false);
            }
            ControlType::POW_REQUEST => {
                let challenge = ProofOfWorkChallenge {
                    nonce: secure_random().unwrap(),
                    difficulty: self.shared.behaviour.lock().unwrap().pow_difficulty,
                    timestamp_ticks: 1234,
                    mac: secure_random().unwrap(),
                };
                let payload = challenge.to_proof_packet(0).payload;
                self.reply(p, ProtocolOpCode::POW_CHALLENGE.0, &payload[..73], false);
                self.pow = Some(challenge);
            }
            ControlType::SESSION_REKEY if self.is_left_alone() => {
                self.crypto.key = self.crypto.key.map(|k| *schedule::rekey_secret(&k));
                self.crypto.sequence = 0;
                self.reply(p, opcode, &control(ControlType::SESSION_REKEY_ACK), false);
            }
            ControlType::CIPHER_UPDATE if self.is_left_alone() => {
                self.crypto.suite = CipherSuiteType(message.reason.0 as u8);
                self.reply(p, opcode, &control(ControlType::CIPHER_UPDATE_ACK), false);
            }
            _ => {}
        }
    }

    /// Nalix hosts switch key or cipher when they get to the request, a little later than they read it. A packet that
    /// arrives in between is lost to them; here it ends the connection.
    fn is_left_alone(&mut self) -> bool {
        let (slow, drop) = {
            let mut b = self.shared.behaviour.lock().unwrap();
            (b.slow_switch, std::mem::take(&mut b.drop_at_switch))
        };
        self.stream.set_read_timeout(Some(Duration::from_millis(if slow { 1000 } else { 10 }))).unwrap();
        let disturbed = self.stream.peek(&mut [0]).is_ok();
        self.stream.set_read_timeout(None).unwrap();
        if disturbed || drop {
            let _ = self.stream.shutdown(Shutdown::Both);
        }
        !disturbed && !drop
    }

    fn challenge(&mut self, p: &Packet) {
        let (ignore, pow, zero_key) = {
            let b = self.shared.behaviour.lock().unwrap();
            (b.ignore_handshake, b.pow_difficulty > 0, b.zero_ephemeral_key)
        };
        if pow {
            let refusal = ControlMessage::new(ControlType::ERROR, ProtocolReason::POW_REQUIRED).to_packet();
            return self.reply(p, refusal.opcode(), &refusal.payload, false);
        }
        if std::mem::replace(&mut self.began, true) {
            return drop(self.stream.shutdown(Shutdown::Both));
        }
        if ignore {
            return;
        }
        let client_key: [u8; 32] = p.payload[..32].try_into().unwrap();
        let client_nonce: [u8; 32] = p.payload[32..64].try_into().unwrap();
        let ephemeral = StaticSecret::from(secure_random::<32>().unwrap());
        let ephemeral_key = if zero_key { [0; 32] } else { PublicKey::from(&ephemeral).to_bytes() };
        let nonce = secure_random::<32>().unwrap();
        let agree = |s: &StaticSecret| s.diffie_hellman(&PublicKey::from(client_key)).to_bytes();
        let master = schedule::master_secret(&agree(&ephemeral), &agree(&self.shared.secret));
        let transcript = schedule::transcript_hash(&client_key, &client_nonce, &ephemeral_key, &nonce);
        let proof = schedule::server_proof(&master, &transcript);
        let key = *schedule::session_key(&master, &client_nonce, &nonce, &transcript);
        self.pending = Some((*master, transcript, key));
        self.reply(p, ProtocolOpCode::SESSION_CHALLENGE.0, &[ephemeral_key, nonce, proof].concat(), false);
    }

    fn establish(&mut self, p: &Packet) {
        if std::mem::take(&mut self.shared.behaviour.lock().unwrap().drop_at_proof) {
            let _ = self.stream.shutdown(Shutdown::Both);
            return;
        }
        let (master, transcript, key) = self.pending.take().unwrap();
        assert_eq!(p.payload, schedule::client_proof(&master, &transcript));
        let token = u64::from_le_bytes(secure_random().unwrap()) | 1;
        self.crypto = Crypto { key: Some(key), token, sequence: 0, suite: CipherSuiteType::CHACHA20_POLY1305 };
        let mut finish = schedule::server_finish_proof(&master, &transcript);
        finish[0] ^= u8::from(self.shared.behaviour.lock().unwrap().forge_finish_proof);
        let payload = [&finish[..], &token.to_le_bytes()].concat();
        self.reply(p, ProtocolOpCode::SESSION_ESTABLISHED.0, &payload, true);
    }

    fn resume(&mut self, p: &Packet) {
        if self.shared.behaviour.lock().unwrap().ignore_resume {
            return;
        }
        if self.shared.behaviour.lock().unwrap().drop_at_resume {
            let _ = self.stream.shutdown(Shutdown::Both);
            return;
        }
        if self.shared.behaviour.lock().unwrap().slow_resume {
            thread::sleep(Duration::from_millis(400));
        }
        let request = ResumeMessage::from_packet(p).unwrap();
        let session = self.shared.session.lock().unwrap().clone();
        let (reject, reflect) = {
            let b = self.shared.behaviour.lock().unwrap();
            (b.reject_resume, b.reflect_resume_proof)
        };
        let window = current_window();
        let known = session.key.filter(|_| session.token == request.session_token && !reject);
        let answer = |token, reason, proof| {
            ResumeMessage { session_token: token, reason, proof }.to_packet(ResumeStage::Response).payload
        };
        let Some(key) = known else {
            let payload = answer(0, ProtocolReason::SESSION_EXPIRED, [0; 32]);
            self.reply(p, p.opcode(), &payload, false);
            let _ = self.stream.shutdown(Shutdown::Both); // as Nalix hosts do
            return;
        };
        if reflect {
            let payload = answer(request.session_token, ProtocolReason::NONE, request.proof);
            return self.reply(p, p.opcode(), &payload, false);
        }
        assert!((window - 1..=window + 1).any(|w| request_proof(&key, request.session_token, w) == request.proof));
        self.crypto = Crypto { token: session.token + 1, ..session };
        let payload = answer(self.crypto.token, ProtocolReason::NONE, response_proof(&key, self.crypto.token, window));
        self.reply(p, p.opcode(), &payload, true);
    }
}
