use std::time::Instant;

use sha3::{Digest, Keccak256};

use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::codec::protocol_frames::ProofOfWorkChallenge;

fn has_leading_zero_bits(hash: &[u8; 32], bits: u8) -> bool {
    let (whole, rest) = (bits as usize / 8, bits % 8);
    hash[..whole].iter().all(|b| *b == 0) && (rest == 0 || hash[whole].leading_zeros() >= u32::from(rest))
}

fn hash(challenge: &ProofOfWorkChallenge, solution: i64) -> [u8; 32] {
    let mut hash = Keccak256::new();
    hash.update(challenge.nonce);
    hash.update([challenge.difficulty]);
    hash.update(challenge.timestamp_ticks.to_le_bytes());
    hash.update(solution.to_le_bytes());
    hash.finalize().into()
}

/// Whether `solution` solves the puzzle.
pub fn verify(challenge: &ProofOfWorkChallenge, solution: i64) -> bool {
    has_leading_zero_bits(&hash(challenge, solution), challenge.difficulty)
}

/// Finds the smallest solution whose hash has `difficulty` leading zero bits, or None once `keep_going` is false.
/// Port of Nalix.Codec.Security.ProofOfWorkSolver.
pub fn solve_while(challenge: &ProofOfWorkChallenge, keep_going: impl Fn() -> bool) -> Option<i64> {
    (0..i64::MAX)
        .take_while(|solution| solution % 4096 != 0 || keep_going())
        .find(|solution| verify(challenge, *solution))
}

/// [`solve_while`] up to `deadline`.
pub fn solve(challenge: &ProofOfWorkChallenge, deadline: Instant) -> Result<i64> {
    solve_while(challenge, || Instant::now() < deadline)
        .ok_or_else(|| NalixError::new(StatusCode::DeadlineExceeded, "Proof-of-work exceeded the handshake timeout"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn solves_and_respects_the_deadline() {
        let mut challenge =
            ProofOfWorkChallenge { nonce: [0xAB; 32], difficulty: 12, timestamp_ticks: 42, mac: [1; 32] };
        let solution = solve(&challenge, Instant::now() + Duration::from_secs(20)).unwrap();
        assert!(verify(&challenge, solution));
        assert_eq!(hash(&challenge, solution)[0], 0);
        challenge.difficulty = 255;
        // Long enough for the clock to be read more than once.
        let error = solve(&challenge, Instant::now() + Duration::from_millis(400)).unwrap_err();
        assert_eq!(error.code, StatusCode::DeadlineExceeded);
    }
}
