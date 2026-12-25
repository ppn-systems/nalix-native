use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::abstractions::networking::packets::{flags, HEADER_SIZE};
use crate::abstractions::status::{NalixError, Result, StatusCode};

/// Frame header with the FRAGMENTED flag | stream id | chunk index | chunk count (u16 LE each) | last-chunk flag (u8).
pub const FRAGMENT_HEADER_SIZE: usize = HEADER_SIZE + 7;
/// Frames of at least this size are split into chunks of this size (FragmentOptions.MaxChunkSize).
pub const MAX_CHUNK_SIZE: usize = 32_000;

const MAX_OPEN_STREAMS: usize = 64;
const STREAM_TIMEOUT: Duration = Duration::from_secs(30);

/// Splits `frame` into the transport frames that carry it.
pub fn split(frame: &[u8], stream_id: u16) -> Vec<Vec<u8>> {
    let total = frame.len().div_ceil(MAX_CHUNK_SIZE) as u16;
    frame
        .chunks(MAX_CHUNK_SIZE)
        .zip(0u16..)
        .map(|(body, index)| {
            let mut chunk = Vec::with_capacity(FRAGMENT_HEADER_SIZE + body.len());
            chunk.extend_from_slice(&[0, 0, flags::FRAGMENTED, 0, 0, 0]);
            chunk.extend_from_slice(&stream_id.to_le_bytes());
            chunk.extend_from_slice(&index.to_le_bytes());
            chunk.extend_from_slice(&total.to_le_bytes());
            chunk.push((index + 1 == total) as u8);
            chunk.extend_from_slice(body);
            chunk
        })
        .collect()
}

/// Whether a transport frame carries only a part of a frame.
pub(crate) fn is_chunk(frame: &[u8]) -> bool {
    frame.len() >= FRAGMENT_HEADER_SIZE && frame[2] & flags::FRAGMENTED != 0
}

struct Stream {
    data: Vec<u8>,
    received: u16,
    total: u16,
    last_activity: Instant,
}

/// Puts the chunks of fragmented frames back together. Port of Nalix.Environment.Fragments.FragmentAssembler:
/// chunks of one stream must arrive in order, streams may interleave.
pub struct FragmentAssembler {
    max_bytes: usize,
    streams: HashMap<u16, Stream>,
}

impl FragmentAssembler {
    pub fn new(max_bytes: usize) -> Self {
        Self { max_bytes, streams: HashMap::new() }
    }

    /// Takes one transport frame. Returns it when it is not a chunk, the whole frame when it was the last chunk, and
    /// None while chunks are missing.
    pub fn add(&mut self, frame: Vec<u8>) -> Result<Option<Vec<u8>>> {
        if is_chunk(&frame) {
            self.add_chunk(&frame)
        } else {
            Ok(Some(frame))
        }
    }

    /// [`add`](Self::add) for a frame that [is a chunk](is_chunk).
    pub(crate) fn add_chunk(&mut self, frame: &[u8]) -> Result<Option<Vec<u8>>> {
        let field = |at: usize| u16::from_le_bytes([frame[at], frame[at + 1]]);
        let (id, index, total) = (field(6), field(8), field(10));
        if id == 0 || index >= total {
            return Err(malformed(id, "invalid header"));
        }
        let body = &frame[FRAGMENT_HEADER_SIZE..];
        let now = Instant::now();

        if index == 0 {
            self.streams.retain(|_, s| now - s.last_activity <= STREAM_TIMEOUT);
            if self.streams.len() >= MAX_OPEN_STREAMS && !self.streams.contains_key(&id) {
                return Err(malformed(id, "too many open streams"));
            }
        }
        let stream = match self.streams.get_mut(&id) {
            Some(stream) => stream,
            None if index == 0 => {
                self.streams.entry(id).or_insert(Stream { data: Vec::new(), received: 0, total, last_activity: now })
            }
            None => return Err(malformed(id, "first chunk missing")),
        };

        let problem = if stream.total != total {
            Some("chunk count changed")
        } else if stream.received != index {
            Some("chunk out of order")
        } else if stream.data.len() + body.len() > self.max_bytes {
            Some("message too large")
        } else {
            None
        };
        if let Some(problem) = problem {
            self.streams.remove(&id);
            return Err(malformed(id, problem));
        }

        stream.data.extend_from_slice(body);
        stream.received += 1;
        stream.last_activity = now;
        if stream.received < total {
            return Ok(None);
        }
        Ok(self.streams.remove(&id).map(|s| s.data))
    }
}

fn malformed(stream_id: u16, what: &str) -> NalixError {
    NalixError::new(StatusCode::DataLoss, format!("Fragment stream {stream_id}: {what}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn split_and_reassemble() {
        for len in [MAX_CHUNK_SIZE, MAX_CHUNK_SIZE + 1, 3 * MAX_CHUNK_SIZE + 5] {
            let mut assembler = FragmentAssembler::new(1 << 20);
            let original = message(len);
            let chunks = split(&original, 7);
            let last = chunks.len() - 1;
            for (i, chunk) in chunks.into_iter().enumerate() {
                assert_eq!(chunk[12], (i == last) as u8);
                let whole = assembler.add(chunk).unwrap();
                assert_eq!(whole, (i == last).then(|| original.clone()));
            }
        }
    }

    #[test]
    fn streams_interleave_and_plain_frames_pass() {
        let mut assembler = FragmentAssembler::new(1 << 20);
        let (a, b) = (split(&message(40_000), 1), split(&message(50_000), 2));
        assert_eq!(assembler.add(a[0].clone()).unwrap(), None);
        assert_eq!(assembler.add(b[0].clone()).unwrap(), None);
        assert_eq!(assembler.add(vec![1, 2, 0, 0, 0, 0]).unwrap(), Some(vec![1, 2, 0, 0, 0, 0]));
        assert_eq!(assembler.add(b[1].clone()).unwrap().unwrap().len(), 50_000);
        assert_eq!(assembler.add(a[1].clone()).unwrap().unwrap().len(), 40_000);
    }

    #[test]
    fn rejects_gaps_and_oversized_messages() {
        let chunks = split(&message(3 * MAX_CHUNK_SIZE), 1);
        let mut assembler = FragmentAssembler::new(1 << 20);
        assert!(assembler.add(chunks[1].clone()).is_err());
        assembler.add(chunks[0].clone()).unwrap();
        assert!(assembler.add(chunks[2].clone()).is_err());
        // A stream with an error is forgotten: its next chunk has no first one.
        assert!(assembler.add(chunks[1].clone()).is_err());
        let mut small = FragmentAssembler::new(MAX_CHUNK_SIZE);
        small.add(chunks[0].clone()).unwrap();
        assert!(small.add(chunks[1].clone()).is_err());
    }

    #[test]
    fn rejects_impossible_headers() {
        let chunks = split(&message(3 * MAX_CHUNK_SIZE), 1);
        let changed = |chunk: &[u8], at: usize, value: u16| {
            let mut chunk = chunk.to_vec();
            chunk[at..at + 2].copy_from_slice(&value.to_le_bytes());
            chunk
        };
        let mut assembler = FragmentAssembler::new(1 << 20);
        for (at, value) in [(6, 0), (8, chunks.len() as u16), (8, u16::MAX), (10, 0)] {
            let error = assembler.add(changed(&chunks[0], at, value)).unwrap_err();
            assert_eq!(error.code, StatusCode::DataLoss);
            assert!(error.message.contains("invalid header"), "{}", error.message);
        }
        assembler.add(chunks[0].clone()).unwrap();
        let error = assembler.add(changed(&chunks[1], 10, 9)).unwrap_err();
        assert!(error.message.contains("chunk count changed"), "{}", error.message);
        // Shorter than a chunk header: an ordinary frame, whatever its flags say.
        let short = vec![0, 0, flags::FRAGMENTED, 0, 0, 0];
        assert_eq!(assembler.add(short.clone()).unwrap(), Some(short));
    }

    #[test]
    fn bounds_the_open_streams() {
        let first = |id| split(&message(MAX_CHUNK_SIZE + 1), id).remove(0);
        let mut assembler = FragmentAssembler::new(1 << 20);
        let ids = 1..=MAX_OPEN_STREAMS as u16;
        ids.clone().for_each(|id| assert_eq!(assembler.add(first(id)).unwrap(), None));
        let error = assembler.add(first(ids.end() + 1)).unwrap_err();
        assert!(error.message.contains("too many open streams"), "{}", error.message);
        // One that finishes makes room, and so does one that is too old.
        assembler.add(split(&message(MAX_CHUNK_SIZE + 1), 1).remove(1)).unwrap().unwrap();
        assembler.add(first(ids.end() + 1)).unwrap();
        assembler.streams.get_mut(&2).unwrap().last_activity -= STREAM_TIMEOUT + STREAM_TIMEOUT;
        assembler.add(first(ids.end() + 2)).unwrap();
        assert!(!assembler.streams.contains_key(&2));
    }
}
