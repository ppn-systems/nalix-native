#[cfg(feature = "tls")]
use std::mem::MaybeUninit;

#[cfg(any(not(feature = "tls"), test))]
use chacha20poly1305::{aead::AeadInPlace, ChaCha20Poly1305};
use poly1305::universal_hash::{KeyInit, UniversalHash};
use poly1305::Poly1305;
#[cfg(feature = "tls")]
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305};
use salsa20::cipher::{KeyIvInit, StreamCipher, StreamCipherSeek};
use salsa20::Salsa20;
use subtle::ConstantTimeEq;
#[cfg(feature = "tls")]
use zeroize::Zeroize;
use zeroize::Zeroizing;

use crate::abstractions::security::CipherSuiteType;
use crate::abstractions::status::{NalixError, Result, StatusCode};

pub const KEY_SIZE: usize = 32;
pub const TAG_SIZE: usize = 16;

/// An authenticated cipher the envelope can carry. Another suite is another implementation plus one line in
/// [`suite`]; the envelope code does not change.
pub trait AeadSuite: Send + Sync {
    fn nonce_size(&self) -> usize;
    /// Encrypts `data` where it is and returns the tag.
    fn seal_in_place(&self, key: &[u8; KEY_SIZE], nonce: &[u8], aad: &[u8], data: &mut [u8]) -> [u8; TAG_SIZE];
    /// Decrypts ciphertext || tag where it is; the tag stays behind. Returns false when it does not verify, and nothing in
    /// `sealed` may be used then.
    fn open_in_place(&self, key: &[u8; KEY_SIZE], nonce: &[u8], aad: &[u8], sealed: &mut [u8]) -> bool;

    /// Returns ciphertext || tag.
    fn seal(&self, key: &[u8; KEY_SIZE], nonce: &[u8], aad: &[u8], plaintext: &[u8]) -> Vec<u8> {
        let mut sealed = Vec::with_capacity(plaintext.len() + TAG_SIZE);
        sealed.extend_from_slice(plaintext);
        let tag = self.seal_in_place(key, nonce, aad, &mut sealed);
        sealed.extend_from_slice(&tag);
        sealed
    }

    /// Returns None when the tag does not verify.
    fn open(&self, key: &[u8; KEY_SIZE], nonce: &[u8], aad: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
        let size = sealed.len().checked_sub(TAG_SIZE)?;
        let mut data = sealed.to_vec();
        let authentic = self.open_in_place(key, nonce, aad, &mut data);
        data.truncate(size);
        authentic.then_some(data)
    }
}

/// The implementation of `suite_type`, or UNIMPLEMENTED.
pub fn suite(suite_type: CipherSuiteType) -> Result<&'static dyn AeadSuite> {
    match suite_type {
        #[cfg(feature = "tls")]
        CipherSuiteType::CHACHA20_POLY1305 => Ok(&RingChaCha20Poly1305Suite),
        #[cfg(not(feature = "tls"))]
        CipherSuiteType::CHACHA20_POLY1305 => Ok(&ChaCha20Poly1305Suite),
        CipherSuiteType::SALSA20_POLY1305 => Ok(&Salsa20Poly1305Suite),
        other => Err(NalixError::new(StatusCode::Unimplemented, format!("Unsupported cipher suite {other:?}"))),
    }
}

/// In pure Rust, for builds without `tls`.
#[cfg(any(not(feature = "tls"), test))]
struct ChaCha20Poly1305Suite;

#[cfg(any(not(feature = "tls"), test))]
impl AeadSuite for ChaCha20Poly1305Suite {
    fn nonce_size(&self) -> usize {
        12
    }

    fn seal_in_place(&self, key: &[u8; KEY_SIZE], nonce: &[u8], aad: &[u8], data: &mut [u8]) -> [u8; TAG_SIZE] {
        ChaCha20Poly1305::new(key.into())
            .encrypt_in_place_detached(nonce.into(), aad, data)
            .expect("messages are far below the 256 GiB limit")
            .into()
    }

    fn open_in_place(&self, key: &[u8; KEY_SIZE], nonce: &[u8], aad: &[u8], sealed: &mut [u8]) -> bool {
        let Some((data, tag)) = sealed.split_last_chunk_mut::<TAG_SIZE>() else { return false };
        ChaCha20Poly1305::new(key.into()).decrypt_in_place_detached(nonce.into(), aad, data, (&*tag).into()).is_ok()
    }
}

/// The same cipher from ring, whose assembly takes a fraction of the time, above all for small packets.
#[cfg(feature = "tls")]
struct RingChaCha20Poly1305Suite;

#[cfg(feature = "tls")]
impl RingChaCha20Poly1305Suite {
    fn with_key<R>(key: &[u8; KEY_SIZE], run: impl FnOnce(&LessSafeKey) -> R) -> R {
        let key = UnboundKey::new(&CHACHA20_POLY1305, key).expect("the key has the right size");
        let mut key = MaybeUninit::new(LessSafeKey::new(key));
        // SAFETY: it has just been initialized.
        let result = run(unsafe { key.assume_init_ref() });
        key.zeroize(); // ring does not. The key owns nothing that would have to be dropped.
        result
    }

    fn nonce(nonce: &[u8]) -> Nonce {
        Nonce::try_assume_unique_for_key(nonce).expect("the nonce has the right size")
    }
}

#[cfg(feature = "tls")]
impl AeadSuite for RingChaCha20Poly1305Suite {
    fn nonce_size(&self) -> usize {
        12
    }

    fn seal_in_place(&self, key: &[u8; KEY_SIZE], nonce: &[u8], aad: &[u8], data: &mut [u8]) -> [u8; TAG_SIZE] {
        let tag = Self::with_key(key, |k| k.seal_in_place_separate_tag(Self::nonce(nonce), Aad::from(aad), data));
        let tag = tag.expect("messages are far below the 256 GiB limit");
        tag.as_ref().try_into().expect("the tag has 16 bytes")
    }

    fn open_in_place(&self, key: &[u8; KEY_SIZE], nonce: &[u8], aad: &[u8], sealed: &mut [u8]) -> bool {
        Self::with_key(key, |k| k.open_in_place(Self::nonce(nonce), Aad::from(aad), sealed).is_ok())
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
    fn nonce_size(&self) -> usize {
        8
    }

    fn seal_in_place(&self, key: &[u8; KEY_SIZE], nonce: &[u8], aad: &[u8], data: &mut [u8]) -> [u8; TAG_SIZE] {
        let (mut cipher, mac_key) = Self::start(key, nonce);
        cipher.apply_keystream(data);
        Self::tag(&mac_key, aad, data)
    }

    fn open_in_place(&self, key: &[u8; KEY_SIZE], nonce: &[u8], aad: &[u8], sealed: &mut [u8]) -> bool {
        let Some((data, tag)) = sealed.split_last_chunk_mut::<TAG_SIZE>() else { return false };
        let (mut cipher, mac_key) = Self::start(key, nonce);
        let authentic = bool::from(Self::tag(&mac_key, aad, data).ct_eq(&*tag));
        if authentic {
            cipher.apply_keystream(data);
        }
        authentic
    }
}

#[cfg(all(test, feature = "tls"))]
mod tests {
    use super::*;
    use crate::environment::random::secure_random;

    #[test]
    fn both_implementations_are_the_same_cipher() {
        let (ring, rust): (&dyn AeadSuite, &dyn AeadSuite) = (&RingChaCha20Poly1305Suite, &ChaCha20Poly1305Suite);
        let (key, nonce) = (secure_random().unwrap(), secure_random::<12>().unwrap());
        let data = secure_random::<1100>().unwrap();
        for size in (0..=260).chain([1000, 1023, 1024, 1100]) {
            let (data, aad) = (&data[..size], &data[..size % 40]);
            let sealed = ring.seal(&key, &nonce, aad, data);
            assert_eq!(sealed, rust.seal(&key, &nonce, aad, data), "{size}");
            for suite in [ring, rust] {
                assert_eq!(suite.open(&key, &nonce, aad, &sealed).as_deref(), Some(data));
                assert_eq!(suite.open(&key, &nonce, aad, &sealed[1..]), None);
                assert_eq!(suite.open(&key, &nonce, aad, &sealed[..size.min(TAG_SIZE - 1)]), None);
            }
        }
    }
}
