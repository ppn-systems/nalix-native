use crate::abstractions::status::{NalixError, Result, StatusCode};

/// Replay window of the stream transports (Nalix SequenceOptions.TcpWindow default).
pub const STREAM_REPLAY_WINDOW: u32 = 32;

/// 32-bit envelope sequence counter with a sliding replay bitmap.
/// Port of Nalix.Environment.Sequencing.SequenceCounter.
#[derive(Debug, Clone, Default)]
pub struct SequenceCounter {
    current: u32,
    bitmap: u32,
}

impl SequenceCounter {
    pub fn new(current: u32) -> Self {
        Self { current, bitmap: 0 }
    }

    /// Last issued (send) or highest accepted (receive) number; 0 means none yet.
    pub fn current(&self) -> u32 {
        self.current
    }

    /// Issues the next number, starting at 1. Never wraps, because a number must not be used twice under one key.
    pub fn issue(&mut self) -> Result<u32> {
        self.current = self.current.checked_add(1).ok_or_else(|| {
            NalixError::new(StatusCode::ResourceExhausted, "Sequence counter overflow: rekey the session")
        })?;
        Ok(self.current)
    }

    /// Whether a received number is new: above the highest seen, or inside the window and not seen yet.
    pub fn is_valid(&self, sequence: u32) -> bool {
        if sequence == 0 {
            return false; // counters issue from 1
        }
        if sequence > self.current {
            return true;
        }
        let delta = self.current - sequence;
        delta < STREAM_REPLAY_WINDOW && (self.bitmap >> delta) & 1 == 0
    }

    /// Records a number that [`is_valid`](Self::is_valid) accepted.
    pub fn accept(&mut self, sequence: u32) {
        if sequence > self.current {
            let delta = sequence - self.current;
            self.bitmap = self.bitmap.checked_shl(delta).unwrap_or(0) | 1;
            self.current = sequence;
        } else if let Some(bit) = 1u32.checked_shl(self.current - sequence) {
            self.bitmap |= bit;
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issues_from_one_and_never_wraps() {
        let mut c = SequenceCounter::default();
        assert_eq!((c.issue().unwrap(), c.issue().unwrap()), (1, 2));
        let mut top = SequenceCounter::new(u32::MAX);
        assert_eq!(top.issue().unwrap_err().code, StatusCode::ResourceExhausted);
    }

    #[test]
    fn replay_window_matches_the_host() {
        let mut c = SequenceCounter::default();
        assert!(!c.is_valid(0));
        assert!(c.is_valid(7));
        c.accept(10);
        assert!(!c.is_valid(10));
        assert!(c.is_valid(9));
        c.accept(9);
        assert!(!c.is_valid(9));
        c.accept(100);
        assert!(!c.is_valid(68));
        assert!(c.is_valid(69));
    }
}
