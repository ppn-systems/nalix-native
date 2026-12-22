use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::ChaCha20Poly1305;
use poly1305::universal_hash::UniversalHash;
use poly1305::Poly1305;
use salsa20::cipher::{KeyIvInit, StreamCipher, StreamCipherSeek};
use salsa20::Salsa20;
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::abstractions::security::CipherSuiteType;
use crate::abstractions::status::{NalixError, Result, StatusCode};

pub const KEY_SIZE: usize = 32;
pub const TAG_SIZE: usize = 16;

/// An authenticated cipher the envelope can carry. Another suite is another implementation plus one line in
/// [`suite`]; the envelope code does not change.
pub trait AeadSuite: Send + Sync {
    fn suite_type(&self) -> CipherSuiteType;
    fn nonce_size(&self) -> usize;
    /// Returns ciphertext || tag.
    fn seal(&self, key: &[u8; KEY_SIZE], nonce: &[u8], aad: &[u8], plaintext: &[u8]) -> Vec<u8>;
    /// Returns None when the tag does not verify.
    fn open(&self, key: &[u8; KEY_SIZE], nonce: &[u8], aad: &[u8], sealed: &[u8]) -> Option<Vec<u8>>;
}

/// The implementation of `suite_type`, or UNIMPLEMENTED.
pub fn suite(suite_type: CipherSuiteType) -> Result<&'static dyn AeadSuite> {
    match suite_type {
        CipherSuiteType::CHACHA20_POLY1305 => Ok(&ChaCha20Poly1305Suite),
        CipherSuiteType::SALSA20_POLY1305 => Ok(&Salsa20Poly1305Suite),
        other => Err(NalixError::new(StatusCode::Unimplemented, format!("Unsupported cipher suite {other:?}"))),
    }
}

struct ChaCha20Poly1305Suite;

impl AeadSuite for ChaCha20Poly1305Suite {
    fn suite_type(&self) -> CipherSuiteType {
        CipherSuiteType::CHACHA20_POLY1305
    }

    fn nonce_size(&self) -> usize {
        12
    }

    fn seal(&self, key: &[u8; KEY_SIZE], nonce: &[u8], aad: &[u8], plaintext: &[u8]) -> Vec<u8> {
        ChaCha20Poly1305::new(key.into())
            .encrypt(nonce.into(), Payload { msg: plaintext, aad })
            .expect("messages are far below the 256 GiB limit")
    }

    fn open(&self, key: &[u8; KEY_SIZE], nonce: &[u8], aad: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
        ChaCha20Poly1305::new(key.into()).decrypt(nonce.into(), Payload { msg: sealed, aad }).ok()
    }
}

/// Salsa20-Poly1305 as Nalix.Codec.Security.Aead.Salsa20Poly1305 defines it: 8-byte nonce, keystream block 0 for the
/// one-time Poly1305 key, payload from block 1 and the RFC 8439 MAC transcript. This is not NaCl secretbox.
struct Salsa20Poly1305Suite;

impl Salsa20Poly1305Suite {
    fn start(key: &[u8; KEY_SIZE], nonce: &[u8]) -> (Salsa20, Zeroizing<[u8; 32]>) {
        let mut cipher = Salsa20::new(key.into(), nonce.into());
        let mut mac_key = Zeroizing::new([0u8; 32]);
        cipher.apply_keystream(mac_key.as_mut());
        cipher.seek(64u32);
        (cipher, mac_key)
    }

    fn tag(mac_key: &[u8; 32], aad: &[u8], ciphertext: &[u8]) -> [u8; TAG_SIZE] {
        let mut mac = Poly1305::new(mac_key.into());
        mac.update_padded(aad);
        mac.update_padded(ciphertext);
        let mut lengths = [0u8; 16];
        lengths[..8].copy_from_slice(&(aad.len() as u64).to_le_bytes());
        lengths[8..].copy_from_slice(&(ciphertext.len() as u64).to_le_bytes());
        mac.update(&[lengths.into()]);
        mac.finalize().into()
    }
}

impl AeadSuite for Salsa20Poly1305Suite {
    fn suite_type(&self) -> CipherSuiteType {
        CipherSuiteType::SALSA20_POLY1305
    }

    fn nonce_size(&self) -> usize {
        8
    }

    fn seal(&self, key: &[u8; KEY_SIZE], nonce: &[u8], aad: &[u8], plaintext: &[u8]) -> Vec<u8> {
        let (mut cipher, mac_key) = Self::start(key, nonce);
        let mut sealed = Vec::with_capacity(plaintext.len() + TAG_SIZE);
        sealed.extend_from_slice(plaintext);
        cipher.apply_keystream(&mut sealed);
        let tag = Self::tag(&mac_key, aad, &sealed);
        sealed.extend_from_slice(&tag);
        sealed
    }

    fn open(&self, key: &[u8; KEY_SIZE], nonce: &[u8], aad: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
        let (ciphertext, tag) = sealed.split_at(sealed.len().checked_sub(TAG_SIZE)?);
        let (mut cipher, mac_key) = Self::start(key, nonce);
        if !bool::from(Self::tag(&mac_key, aad, ciphertext).ct_eq(tag)) {
            return None;
        }
        let mut plaintext = ciphertext.to_vec();
        cipher.apply_keystream(&mut plaintext);
        Some(plaintext)
    }
}
