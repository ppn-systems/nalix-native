//! Handshake key schedule: HKDF over HMAC-Keccak256, as in Nalix.Codec.Security.HandshakeX25519.

use sha3::{Digest, Keccak256};
use zeroize::Zeroizing;

use super::hmac_keccak256;

pub type Key = Zeroizing<[u8; 32]>;

/// HKDF-Expand, first block.
fn expand(prk: &[u8; 32], info: &[&[u8]]) -> [u8; 32] {
    let mut parts = info.to_vec();
    parts.push(&[1]);
    hmac_keccak256(prk, &parts)
}

/// HKDF-Extract of ephemeral-ephemeral || static-ephemeral with an all-zero salt.
pub fn master_secret(shared_ee: &[u8; 32], shared_se: &[u8; 32]) -> Key {
    Zeroizing::new(hmac_keccak256(&[0u8; 32], &[shared_ee, shared_se]))
}

/// Keccak-256 over the four values, each preceded by its length (i32 LE).
pub fn transcript_hash(
    client_key: &[u8; 32],
    client_nonce: &[u8; 32],
    server_key: &[u8; 32],
    server_nonce: &[u8; 32],
) -> [u8; 32] {
    let mut hash = Keccak256::new();
    for part in [client_key, client_nonce, server_key, server_nonce] {
        hash.update(32i32.to_le_bytes());
        hash.update(part);
    }
    hash.finalize().into()
}

pub fn server_proof(master: &[u8; 32], transcript: &[u8; 32]) -> [u8; 32] {
    expand(master, &[b"nalix-handshake/server-proof", transcript])
}

pub fn client_proof(master: &[u8; 32], transcript: &[u8; 32]) -> [u8; 32] {
    expand(master, &[b"nalix-handshake/client-proof", transcript])
}

pub fn server_finish_proof(master: &[u8; 32], transcript: &[u8; 32]) -> [u8; 32] {
    expand(master, &[b"nalix-handshake/server-finish", transcript])
}

pub fn session_key(master: &[u8; 32], client_nonce: &[u8; 32], server_nonce: &[u8; 32], transcript: &[u8; 32]) -> Key {
    Zeroizing::new(expand(master, &[b"nalix-handshake/session", client_nonce, server_nonce, transcript]))
}

/// The key that follows `current` after a rekey.
pub fn rekey_secret(current: &[u8; 32]) -> Key {
    Zeroizing::new(expand(current, &[b"nalix-session/rekey"]))
}
