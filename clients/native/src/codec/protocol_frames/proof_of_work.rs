use super::{bytes_at, fixed_payload, system_packet};
use crate::abstractions::networking::packets::{priority, Packet};
use crate::abstractions::networking::protocols::ProtocolOpCode;
use crate::abstractions::status::{NalixError, Result, StatusCode};

const SIZE: usize = 73;

/// POW_CHALLENGE payload: nonce (32) | difficulty (u8) | timestamp ticks (i64 LE) | MAC (32).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProofOfWorkChallenge {
    pub nonce: [u8; 32],
    pub difficulty: u8,
    pub timestamp_ticks: i64,
    pub mac: [u8; 32],
}

impl ProofOfWorkChallenge {
    pub fn from_packet(packet: &Packet) -> Result<Self> {
        let p = fixed_payload::<SIZE>(packet, "ProofOfWorkChallenge")?;
        let challenge = Self {
            nonce: bytes_at(p, 0),
            difficulty: p[32],
            timestamp_ticks: i64::from_le_bytes(bytes_at(p, 33)),
            mac: bytes_at(p, 41),
        };
        // The checks of ProofOfWorkChallenge.Validate on the host.
        if challenge.nonce == [0; 32] || challenge.mac == [0; 32] || challenge.timestamp_ticks <= 0 {
            return Err(NalixError::new(StatusCode::DataLoss, "Malformed ProofOfWorkChallenge"));
        }
        Ok(challenge)
    }

    /// POW_PROOF: the challenge followed by the solution (i64 LE).
    pub fn to_proof_packet(&self, solution: i64) -> Packet {
        let mut p = Vec::with_capacity(SIZE + 8);
        p.extend_from_slice(&self.nonce);
        p.push(self.difficulty);
        p.extend_from_slice(&self.timestamp_ticks.to_le_bytes());
        p.extend_from_slice(&self.mac);
        p.extend_from_slice(&solution.to_le_bytes());
        system_packet(ProtocolOpCode::POW_PROOF, priority::URGENT, p)
    }
}
