use super::frame_compression;
use crate::abstractions::networking::packets::{flags, Packet, HEADER_SIZE};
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
    if let Some(e) = encryption {
        header.flags |= flags::ENCRYPTED;
        payload = std::borrow::Cow::Owned(envelope::seal(e.key, e.suite, e.sequence, &header.encode(), &payload)?);
    }

    let mut bytes = Vec::with_capacity(HEADER_SIZE + payload.len());
    bytes.extend_from_slice(&header.encode());
    bytes.extend_from_slice(&payload);
    Ok(bytes)
}

/// Reverses [`encode`]. Also returns the envelope sequence number of an encrypted frame.
pub fn decode(bytes: &[u8], key: Option<&[u8; 32]>) -> Result<(Packet, Option<u32>)> {
    let mut packet = Packet::decode(bytes)?;
    let mut sequence = None;

    if packet.header.flags & flags::ENCRYPTED != 0 {
        let key = key.ok_or_else(|| {
            NalixError::new(StatusCode::FailedPrecondition, "Received an encrypted frame without a session key")
        })?;
        let opened = envelope::open(key, &packet.header.encode(), &packet.payload)?;
        packet.payload = opened.plaintext;
        packet.header.flags &= !flags::ENCRYPTED;
        sequence = Some(opened.sequence);
    }
    if packet.header.flags & flags::COMPRESSED != 0 {
        packet.payload = frame_compression::decompress(&packet.payload)?;
        packet.header.flags &= !flags::COMPRESSED;
    }
    Ok((packet, sequence))
}
