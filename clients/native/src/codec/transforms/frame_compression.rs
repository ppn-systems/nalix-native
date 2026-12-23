use crate::abstractions::status::{NalixError, Result, StatusCode};

/// Largest payload that is compressed or accepted after decompression (LZ4CompressionConstants.MaxBlockSize). Hosts drop
/// a compressed frame above it, so larger payloads travel uncompressed.
pub const MAX_ORIGINAL_SIZE: usize = 256 * 1024;

const HEADER_SIZE: usize = 8;
/// LZ4 cannot expand data by more than this factor.
const MAX_EXPANSION: usize = 255;

/// Compresses into original size (i32 LE) | total size (i32 LE) | raw LZ4 block. Returns None unless that saves at
/// least 12.5 %. Matches Nalix.Codec.Transforms.FrameCompression.
pub fn compress(payload: &[u8]) -> Option<Vec<u8>> {
    if payload.is_empty() || payload.len() > MAX_ORIGINAL_SIZE {
        return None;
    }
    let block = lz4_flex::block::compress(payload);
    if block.len() > payload.len() - (payload.len() >> 3) {
        return None;
    }
    let total = HEADER_SIZE + block.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&(payload.len() as i32).to_le_bytes());
    out.extend_from_slice(&(total as i32).to_le_bytes());
    out.extend_from_slice(&block);
    Some(out)
}

/// Reverses [`compress`]. Sizes are checked before anything is allocated.
pub fn decompress(frame: &[u8]) -> Result<Vec<u8>> {
    let corrupt = |what: &str| NalixError::new(StatusCode::DataLoss, format!("Corrupt LZ4 frame: {what}"));

    let Some((header, block)) = frame.split_first_chunk::<HEADER_SIZE>() else {
        return Err(corrupt("no header"));
    };
    let original = i32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let total = i32::from_le_bytes([header[4], header[5], header[6], header[7]]);
    let original = usize::try_from(original).ok().filter(|n| (1..=MAX_ORIGINAL_SIZE).contains(n));
    let Some(original) = original else {
        return Err(corrupt("invalid original size"));
    };
    if usize::try_from(total) != Ok(frame.len()) {
        return Err(corrupt("size does not match"));
    }
    if original > block.len() * MAX_EXPANSION + 64 {
        return Err(corrupt("implausible original size"));
    }

    let mut out = vec![0u8; original];
    match lz4_flex::block::decompress_into(block, &mut out) {
        Ok(written) if written == original => Ok(out),
        Ok(_) => Err(corrupt("wrong original size")),
        Err(e) => Err(corrupt(&e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_skips_incompressible_data() {
        for len in [32, 512, 4096, 200_000] {
            let data: Vec<u8> = (0..len).map(|i| (i / 40) as u8).collect();
            assert_eq!(decompress(&compress(&data).unwrap()).unwrap(), data);
        }
        assert!(compress(&vec![0; MAX_ORIGINAL_SIZE]).is_some());
        assert_eq!(compress(&vec![0; MAX_ORIGINAL_SIZE + 1]), None);
        assert_eq!(compress(&[]), None);
        assert_eq!(compress(&crate::environment::random::secure_random::<600>().unwrap()), None);
    }

    #[test]
    fn refuses_malformed_frames() {
        let good = compress(&[7u8; 1000]).unwrap();
        for len in 0..good.len() {
            assert!(decompress(&good[..len]).is_err());
        }
        let with_original = |n: i32| [&n.to_le_bytes()[..], &good[4..]].concat();
        for original in [0, -1, 999, 1001, i32::MAX] {
            assert!(decompress(&with_original(original)).is_err(), "{original}");
        }
    }

    #[test]
    fn a_tiny_frame_cannot_claim_a_huge_original() {
        let mut frame = compress(&[7u8; 1000]).unwrap();
        frame[..4].copy_from_slice(&(MAX_ORIGINAL_SIZE as i32).to_le_bytes());
        assert!(decompress(&frame).unwrap_err().message.contains("implausible"));

        // The most it may claim is still tried, and one byte more is not.
        let block = frame.len() - HEADER_SIZE;
        for (extra, refused) in [(0, false), (1, true)] {
            let claim = (block * MAX_EXPANSION + 64 + extra) as i32;
            frame[..4].copy_from_slice(&claim.to_le_bytes());
            assert_eq!(decompress(&frame).unwrap_err().message.contains("implausible"), refused, "{claim}");
        }
    }

    #[test]
    fn saving_exactly_an_eighth_is_enough() {
        let random = crate::environment::random::secure_random::<600>().unwrap();
        let (mut exact, mut short) = (false, false);
        for zeros in 0..200 {
            let data = [&random[..], &vec![0; zeros]].concat();
            let limit = data.len() - data.len() / 8;
            let block = lz4_flex::block::compress(&data).len();
            assert_eq!(compress(&data).is_some(), block <= limit, "{zeros}");
            exact |= block == limit;
            short |= block == limit + 1;
        }
        assert!(exact && short);
    }
}
