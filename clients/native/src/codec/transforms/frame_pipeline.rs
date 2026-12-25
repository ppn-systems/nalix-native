use super::frame_compression;
use crate::abstractions::networking::packets::{flags, Packet, PacketHeader, HEADER_SIZE};
use crate::abstractions::security::CipherSuiteType;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::codec::security::envelope;

/// How the outbound pipeline encrypts one frame.
pub struct Encryption<'a> {
    pub key: &'a [u8; 32],
    pub suite: CipherSuiteType,
    pub sequence: u32,
}

/// Turns a packet into wire bytes: compress (payloads of at least `compression_threshold` bytes, when it pays off),
/// then encrypt. The additional data is the frame header exactly as sent, so the header is authenticated too.
/// Matches FramePipeline.ProcessOutbound.
pub fn encode(
    packet: &Packet,
    compression_threshold: Option<usize>,
    encryption: Option<Encryption>,
) -> Result<Vec<u8>> {
    let mut header = packet.header;
    let mut payload = std::borrow::Cow::Borrowed(&packet.payload);

    if compression_threshold.is_some_and(|threshold| payload.len() >= threshold) {
        if let Some(compressed) = frame_compression::compress(&payload) {
            header.flags |= flags::COMPRESSED;
            payload = std::borrow::Cow::Owned(compressed);
        }
    }
    let Some(e) = encryption else {
        return Ok([&header.encode()[..], &payload].concat());
    };
    header.flags |= flags::ENCRYPTED;
    let header = header.encode();
    let mut bytes = Vec::with_capacity(HEADER_SIZE + envelope::sealed_size(payload.len()));
    bytes.extend_from_slice(&header);
    envelope::seal_into(&mut bytes, e.key, e.suite, e.sequence, &header, &payload)?;
    Ok(bytes)
}

/// Reverses [`encode`]. Also returns the envelope sequence number of an encrypted frame.
pub fn decode(bytes: &[u8], key: Option<&[u8; 32]>) -> Result<(Packet, Option<u32>)> {
    let mut header = PacketHeader::decode(bytes)?;
    let mut payload = std::borrow::Cow::Borrowed(&bytes[HEADER_SIZE..]);
    let mut sequence = None;

    if header.flags & flags::ENCRYPTED != 0 {
        let key = key.ok_or_else(|| {
            NalixError::new(StatusCode::FailedPrecondition, "Received an encrypted frame without a session key")
        })?;
        let opened = envelope::open(key, &header.encode(), &payload)?;
        payload = opened.plaintext.into();
        header.flags &= !flags::ENCRYPTED;
        sequence = Some(opened.sequence);
    }
    if header.flags & flags::COMPRESSED != 0 {
        payload = frame_compression::decompress(&payload)?.into();
        header.flags &= !flags::COMPRESSED;
    }
    Ok((Packet { header, payload: payload.into_owned() }, sequence))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::environment::random::secure_random;

    fn encryption(key: &[u8; 32]) -> Option<Encryption<'_>> {
        Some(Encryption { key, suite: CipherSuiteType::CHACHA20_POLY1305, sequence: 3 })
    }

    #[test]
    fn compresses_from_the_threshold_on_and_restores_the_packet() {
        let secret = secure_random().unwrap();
        for size in [0, 511, 512, 5000] {
            let packet = Packet::new(0x0102, vec![9; size]).with_priority(2).with_sequence_id(77);
            for encrypted in [false, true] {
                let bytes = encode(&packet, Some(512), encryption(&secret).filter(|_| encrypted)).unwrap();
                assert_eq!(bytes[2] & flags::COMPRESSED != 0, size >= 512, "{size}");
                assert_eq!(bytes[2] & flags::ENCRYPTED != 0, encrypted);
                assert_eq!(decode(&bytes, Some(&secret)).unwrap(), (packet.clone(), encrypted.then_some(3)));
            }
            assert_eq!(encode(&packet, None, None).unwrap(), packet.encode());
        }
    }

    #[test]
    fn needs_the_key_and_an_untouched_frame() {
        let secret = secure_random().unwrap();
        let bytes = encode(&Packet::new(1, b"hidden"), None, encryption(&secret)).unwrap();
        assert!(!bytes.windows(6).any(|part| part == b"hidden"));
        assert_eq!(decode(&bytes, None).unwrap_err().code, StatusCode::FailedPrecondition);
        assert_eq!(decode(&bytes[..5], None).unwrap_err().code, StatusCode::OutOfRange);
        for at in 0..bytes.len() {
            let mut forged = bytes.clone();
            forged[at] ^= 0x80;
            assert_ne!(decode(&forged, Some(&secret)).ok().map(|d| d.1), Some(Some(3)), "byte {at} is not protected");
        }
    }
}
