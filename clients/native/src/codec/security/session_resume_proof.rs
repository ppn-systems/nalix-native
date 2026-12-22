//! Proofs that a peer holds the key of the session being resumed. Matches SessionResumeProof on the host.

use std::time::{SystemTime, UNIX_EPOCH};

use subtle::{Choice, ConstantTimeEq};

use super::hmac_keccak256;

const WINDOW_SECONDS: u64 = 30;
/// Keeps a response apart from a request, so that a reflected request proof does not verify (Nalix 14.4.4).
const RESPONSE_LABEL: &[u8] = b"nalix.resume.response";

/// The time window a proof made now is bound to.
pub fn current_window() -> i64 {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    (seconds / WINDOW_SECONDS) as i64
}

pub fn request_proof(secret: &[u8; 32], token: u64, window: i64) -> [u8; 32] {
    hmac_keccak256(secret, &[&token.to_le_bytes(), &window.to_le_bytes()])
}

pub fn response_proof(secret: &[u8; 32], new_token: u64, window: i64) -> [u8; 32] {
    hmac_keccak256(secret, &[RESPONSE_LABEL, &new_token.to_le_bytes(), &window.to_le_bytes()])
}

/// Checks the server's proof against the previous, current and next window.
pub fn verify_response(secret: &[u8; 32], new_token: u64, proof: &[u8; 32]) -> bool {
    let now = current_window();
    (now - 1..=now + 1)
        .fold(Choice::from(0), |valid, window| valid | response_proof(secret, new_token, window).ct_eq(proof))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_neighbouring_windows_but_not_a_reflected_request() {
        let (secret, now) = ([3u8; 32], current_window());
        for skew in -1..=1 {
            assert!(verify_response(&secret, 5, &response_proof(&secret, 5, now + skew)));
        }
        assert!(!verify_response(&secret, 5, &response_proof(&secret, 5, now - 3)));
        assert!(!verify_response(&secret, 6, &response_proof(&secret, 5, now)));
        assert!(!verify_response(&secret, 5, &request_proof(&secret, 5, now)));
    }

    #[test]
    fn a_window_lasts_half_a_minute() {
        let seconds = || SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64;
        let (before, window, after) = (seconds(), current_window(), seconds());
        assert!((window * 30..window * 30 + 30).any(|second| (before..=after).contains(&second)));
    }

    #[test]
    fn windows_two_steps_away_are_refused() {
        let (secret, now) = ([3u8; 32], current_window());
        // The clock may pass into the next window between the two readings, so -2 and +3 are the nearest certain ones.
        assert!(!verify_response(&secret, 5, &response_proof(&secret, 5, now - 2)));
        assert!(!verify_response(&secret, 5, &response_proof(&secret, 5, now + 3)));
        assert!(!verify_response(&[4; 32], 5, &response_proof(&secret, 5, now)));
    }
}
