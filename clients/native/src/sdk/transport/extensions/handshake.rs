use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::{Duration, Instant};

use subtle::ConstantTimeEq;
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

use crate::abstractions::networking::packets::{priority, Packet};
use crate::abstractions::networking::protocols::{ControlType, ProtocolOpCode, ProtocolReason};
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::codec::protocol_frames::{bytes_at, fixed_payload, system_packet, ControlMessage, ProofOfWorkChallenge};
use crate::codec::security::handshake_x25519::{self as schedule, Key};
use crate::codec::security::proof_of_work;
use crate::environment::random::secure_random;
use crate::sdk::transport::internal::caller::Caller;
use crate::sdk::transport::internal::core::{Core, Exchange};

/// What a handshake established.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandshakeResult {
    pub session_token: u64,
    /// The server's static key, verified by the handshake.
    pub server_public_key: [u8; 32],
}

/// A server key that was trusted because no other was known.
pub type NewlyTrusted = Option<[u8; 32]>;

/// Runs the authenticated X25519 handshake on an open connection, unless that is authenticated already. Matches
/// HandshakeExtensions.HandshakeAsync.
pub fn handshake(caller: Caller) -> Result<HandshakeResult> {
    let (result, trusted) = {
        let _turn = caller.take_turn(caller.epoch(), Some(caller.options.connect_timeout), false)?;
        match established(&caller) {
            Some(result) => (result, None), // hosts refuse a second one
            None => negotiate(caller)?,
        }
    };
    report(&caller, trusted);
    Ok(result)
}

/// The handshake itself, for a caller whose turn it is and who [reports](report) the key once it is over.
pub fn negotiate(caller: Caller) -> Result<(HandshakeResult, NewlyTrusted)> {
    let link = caller.begin_authentication();
    let result = ClientHandshake::new(caller)?.run()?;
    caller.mark_authenticated(link);
    Ok(result)
}

pub fn report(core: &Core, trusted: NewlyTrusted) {
    if let (Some(key), Some(on_trusted)) = (trusted, &core.options.on_server_key_trusted) {
        let _ = catch_unwind(AssertUnwindSafe(|| on_trusted(&key)));
    }
}

/// What an earlier handshake established, if the connection is authenticated.
fn established(core: &Core) -> Option<HandshakeResult> {
    if !core.is_authenticated() {
        return None;
    }
    core.with_state(|s| {
        let server_public_key = core.options.server_public_key.or(s.trusted_server_key)?;
        Some(HandshakeResult { session_token: s.session_token, server_public_key })
    })
}

struct ServerChallenge {
    ephemeral_key: [u8; 32],
    nonce: [u8; 32],
    proof: [u8; 32],
}

struct Keys {
    master: Key,
    transcript: [u8; 32],
    session: Key,
}

/// One run of the client side. Its secrets are wiped when it is dropped.
///
/// Every handshake frame is plaintext. The session state stays untouched until [`establish`](Self::establish), so a
/// handshake that fails earlier leaves the previous session resumable; one that fails there leaves no key installed.
struct ClientHandshake<'a> {
    caller: Caller<'a>,
    secret: StaticSecret,
    public: [u8; 32],
    nonce: [u8; 32],
    deadline: Instant,
    epoch: u64,
}

impl<'a> ClientHandshake<'a> {
    fn new(caller: Caller<'a>) -> Result<Self> {
        let secret = StaticSecret::from(*Zeroizing::new(secure_random::<32>()?));
        Ok(Self {
            caller,
            public: PublicKey::from(&secret).to_bytes(),
            secret,
            nonce: secure_random()?,
            deadline: Instant::now() + caller.options.connect_timeout,
            epoch: caller.epoch(),
        })
    }

    fn run(&self) -> Result<(HandshakeResult, NewlyTrusted)> {
        let options = &self.caller.options;
        let known = options.server_public_key.or_else(|| self.caller.with_state(|s| s.trusted_server_key));
        if known.is_none() && !options.allow_tofu {
            return Err(NalixError::new(StatusCode::PermissionDenied, "server_public_key is required without TOFU"));
        }

        let challenge = self.request_challenge()?;
        let shared_ee = self.agree(&challenge.ephemeral_key)?;
        let server_public_key = match known {
            Some(key) => key,
            None => self.fetch_server_key()?,
        };
        let keys = self.derive_keys(&challenge, &shared_ee, &server_public_key)?;
        let session_token = self.establish(&keys)?;

        if known.is_none() {
            self.caller.with_state(|s| s.trusted_server_key = Some(server_public_key));
        }
        let trusted = known.is_none().then_some(server_public_key);
        Ok((HandshakeResult { session_token, server_public_key }, trusted))
    }

    /// SESSION_INIT -> SESSION_CHALLENGE, with a proof of work first when the host asks for one.
    fn request_challenge(&self) -> Result<ServerChallenge> {
        let mut reply =
            self.exchange(self.init_packet(), |p| is(p, ProtocolOpCode::SESSION_CHALLENGE) || is_pow_required(p))?;
        if is_pow_required(&reply) {
            self.prove_work()?;
            reply = self.exchange(self.init_packet(), |p| is(p, ProtocolOpCode::SESSION_CHALLENGE))?;
        }
        let p = fixed_payload::<96>(&reply, "SessionChallenge")?;
        Ok(ServerChallenge { ephemeral_key: bytes_at(p, 0), nonce: bytes_at(p, 32), proof: bytes_at(p, 64) })
    }

    fn prove_work(&self) -> Result<()> {
        let request = ControlMessage::new(ControlType::POW_REQUEST, ProtocolReason::NONE).to_packet();
        let reply = self.exchange(request, |p| is(p, ProtocolOpCode::POW_CHALLENGE))?;
        let challenge = ProofOfWorkChallenge::from_packet(&reply)?;
        let wanted = || self.caller.check().and_then(|()| self.caller.check_connected(self.epoch));
        let keep_going = || Instant::now() < self.deadline && wanted().is_ok();
        let Some(solution) = proof_of_work::solve_while(&challenge, keep_going) else {
            wanted()?;
            return Err(timed_out());
        };
        // There is no reply; the next SESSION_INIT follows at once.
        self.caller.transmit(&self.caller.stamp(challenge.to_proof_packet(solution)), Some(false))
    }

    fn init_packet(&self) -> Packet {
        system_packet(ProtocolOpCode::SESSION_INIT, priority::URGENT, [self.public, self.nonce].concat())
    }

    fn fetch_server_key(&self) -> Result<[u8; 32]> {
        let request = ControlMessage::new(ControlType::PUBLIC_KEY_REQUEST, ProtocolReason::NONE).to_packet();
        let reply = self.exchange(request, |p| is(p, ProtocolOpCode::SESSION_TOFU))?;
        fixed_payload::<32>(&reply, "SessionTofu").copied()
    }

    fn agree(&self, public_key: &[u8; 32]) -> Result<Key> {
        let shared = self.secret.diffie_hellman(&PublicKey::from(*public_key));
        if !shared.was_contributory() {
            return Err(NalixError::new(
                StatusCode::Unauthenticated,
                "Key agreement failed: the shared secret is all zero",
            ));
        }
        Ok(Zeroizing::new(shared.to_bytes()))
    }

    fn derive_keys(&self, challenge: &ServerChallenge, shared_ee: &Key, server_key: &[u8; 32]) -> Result<Keys> {
        let master = schedule::master_secret(shared_ee, &*self.agree(server_key)?);
        let transcript =
            schedule::transcript_hash(&self.public, &self.nonce, &challenge.ephemeral_key, &challenge.nonce);
        verify(&challenge.proof, &schedule::server_proof(&master, &transcript), "SessionChallenge")?;
        let session = schedule::session_key(&master, &self.nonce, &challenge.nonce, &transcript);
        Ok(Keys { master, transcript, session })
    }

    /// SESSION_PROOF -> SESSION_ESTABLISHED. The host switches keys when it reads the proof, so its reply is already
    /// encrypted under the new one.
    fn establish(&self, keys: &Keys) -> Result<u64> {
        self.caller.with_state(|s| s.install_key(keys.session.clone()));
        let confirm = || {
            let proof = schedule::client_proof(&keys.master, &keys.transcript);
            let packet = system_packet(ProtocolOpCode::SESSION_PROOF, priority::HIGH, proof);
            let reply = self.exchange(packet, |p| is(p, ProtocolOpCode::SESSION_ESTABLISHED))?;
            let p = fixed_payload::<40>(&reply, "SessionEstablished")?;
            let expected = schedule::server_finish_proof(&keys.master, &keys.transcript);
            verify(&bytes_at(p, 0), &expected, "SessionEstablished")?;
            Ok(u64::from_le_bytes(bytes_at(p, 32)))
        };
        let token = confirm();
        self.caller.with_state(|s| match &token {
            Ok(token) => s.activate(*token),
            Err(_) => s.clear(),
        });
        token
    }

    fn exchange(&self, packet: Packet, predicate: impl Fn(&Packet) -> bool + Send + 'static) -> Result<Packet> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left < Duration::from_millis(1) {
            return Err(timed_out());
        }
        self.caller.exchange(&self.caller.stamp(packet), Exchange::plaintext(left, predicate))
    }
}

fn timed_out() -> NalixError {
    NalixError::new(StatusCode::DeadlineExceeded, "The handshake timed out")
}

fn is(packet: &Packet, opcode: ProtocolOpCode) -> bool {
    packet.opcode() == opcode.0
}

fn is_pow_required(packet: &Packet) -> bool {
    ControlMessage::from_packet(packet) == Some(ControlMessage::new(ControlType::ERROR, ProtocolReason::POW_REQUIRED))
}

fn verify(actual: &[u8; 32], expected: &[u8; 32], name: &str) -> Result<()> {
    if bool::from(actual.ct_eq(expected)) {
        return Ok(());
    }
    Err(NalixError::new(StatusCode::Unauthenticated, format!("{name} proof is invalid: wrong server key or tampering")))
}
