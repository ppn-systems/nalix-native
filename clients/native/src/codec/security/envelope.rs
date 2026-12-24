use super::aead::{suite, KEY_SIZE, TAG_SIZE};
use crate::abstractions::security::CipherSuiteType;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::environment::random::secure_random;

/// Magic "NALX" | version | suite | flags | nonce length | sequence (u32 LE).
pub const ENVELOPE_HEADER_SIZE: usize = 12;
const MAGIC: [u8; 4] = *b"NALX";
const VERSION: u8 = 1;
const MAX_NONCE_SIZE: usize = 12;

/// An opened envelope.
#[derive(Debug, PartialEq, Eq)]
pub struct Opened {
    pub plaintext: Vec<u8>,
    pub sequence: u32,
}

/// Seals `plaintext` into header || nonce || ciphertext || tag. The additional data is header || nonce || `aad`.
/// Matches Nalix.Codec.Security.EnvelopeCipher.
pub fn seal(
    key: &[u8; KEY_SIZE],
    suite_type: CipherSuiteType,
    sequence: u32,
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>> {
    let mut envelope = Vec::with_capacity(sealed_size(plaintext.len()));
    seal_into(&mut envelope, key, suite_type, sequence, aad, plaintext)?;
    Ok(envelope)
}

/// The most an envelope around `plaintext_size` bytes takes.
pub(crate) fn sealed_size(plaintext_size: usize) -> usize {
    ENVELOPE_HEADER_SIZE + MAX_NONCE_SIZE + plaintext_size + TAG_SIZE
}

/// [`seal`], appended to `out`.
pub(crate) fn seal_into(
    out: &mut Vec<u8>,
    key: &[u8; KEY_SIZE],
    suite_type: CipherSuiteType,
    sequence: u32,
    aad: &[u8],
    plaintext: &[u8],
) -> Result<()> {
    let suite = suite(suite_type)?;
    let nonce_size = suite.nonce_size();
    let nonce = &secure_random::<MAX_NONCE_SIZE>()?[..nonce_size];

    let start = out.len();
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&[VERSION, suite_type.0, 0, nonce_size as u8]);
    out.extend_from_slice(&sequence.to_le_bytes());
    out.extend_from_slice(nonce);
    let aad = [&out[start..], aad].concat();

    let start = out.len();
    out.extend_from_slice(plaintext);
    let tag = suite.seal_in_place(key, nonce, &aad, &mut out[start..]);
    out.extend_from_slice(&tag);
    Ok(())
}

/// Opens an envelope made by [`seal`] with the same `aad`. The suite is read from the header.
pub fn open(key: &[u8; KEY_SIZE], aad: &[u8], envelope: &[u8]) -> Result<Opened> {
    let invalid = |what: &str| NalixError::new(StatusCode::InvalidArgument, format!("Invalid envelope: {what}"));

    let Some((header, rest)) = envelope.split_first_chunk::<ENVELOPE_HEADER_SIZE>() else {
        return Err(NalixError::new(StatusCode::OutOfRange, "Envelope is too short"));
    };
    if header[..4] != MAGIC {
        return Err(invalid("wrong magic"));
    }
    if header[4] != VERSION {
        return Err(invalid("unknown version"));
    }
    let suite = suite(CipherSuiteType(header[5]))?;
    let nonce_size = suite.nonce_size();
    if header[7] as usize != nonce_size {
        return Err(invalid("wrong nonce length"));
    }
    if rest.len() < nonce_size + TAG_SIZE {
        return Err(NalixError::new(StatusCode::OutOfRange, "Envelope is too short"));
    }

    let (nonce, sealed) = rest.split_at(nonce_size);
    let plaintext = suite
        .open(key, nonce, &[header.as_slice(), nonce, aad].concat(), sealed)
        .ok_or_else(|| NalixError::new(StatusCode::Unauthenticated, "Envelope authentication failed"))?;
    let sequence = u32::from_le_bytes([header[8], header[9], header[10], header[11]]);
    Ok(Opened { plaintext, sequence })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_authenticates_every_part() {
        let key = secure_random().unwrap();
        let other_key = secure_random().unwrap();
        for suite in [CipherSuiteType::CHACHA20_POLY1305, CipherSuiteType::SALSA20_POLY1305] {
            for len in [0, 1, 63, 64, 65, 1000] {
                let plaintext = vec![0x5A; len];
                let sealed = seal(&key, suite, 9, b"aad", &plaintext).unwrap();
                assert_eq!(open(&key, b"aad", &sealed).unwrap(), Opened { plaintext, sequence: 9 });
                assert!(open(&key, b"xyz", &sealed).is_err());
                assert!(open(&other_key, b"aad", &sealed).is_err());
                for at in 0..sealed.len() {
                    let mut forged = sealed.clone();
                    forged[at] ^= 1;
                    assert!(open(&key, b"aad", &forged).is_err(), "byte {at} is not protected");
                }
            }
        }
        assert_eq!(seal(&key, CipherSuiteType::CHACHA20, 1, b"", b"").unwrap_err().code, StatusCode::Unimplemented);
    }

    #[test]
    fn refuses_truncated_envelopes() {
        let key = secure_random().unwrap();
        let sealed = seal(&key, CipherSuiteType::CHACHA20_POLY1305, 1, b"", b"hello").unwrap();
        for len in 0..sealed.len() {
            assert!(open(&key, b"", &sealed[..len]).is_err());
        }
    }
}
