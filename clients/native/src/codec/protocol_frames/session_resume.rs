use super::{bytes_at, fixed_payload, system_packet};
use crate::abstractions::networking::packets::{priority, Packet};
use crate::abstractions::networking::protocols::{ProtocolOpCode, ProtocolReason};
use crate::abstractions::status::Result;

const SIZE: usize = 43;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumeStage {
    Request = 1,
    Response = 2,
}

/// SESSION_SIGNAL payload: stage (u8) | session token (u64 LE) | reason (u16 LE) | proof (32).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeMessage {
    pub session_token: u64,
    pub reason: ProtocolReason,
    pub proof: [u8; 32],
}

impl ResumeMessage {
    pub fn is_stage(packet: &Packet, stage: ResumeStage) -> bool {
        packet.opcode() == ProtocolOpCode::SESSION_SIGNAL.0 && packet.payload.first() == Some(&(stage as u8))
    }

    pub fn to_packet(&self, stage: ResumeStage) -> Packet {
        let mut p = Vec::with_capacity(SIZE);
        p.push(stage as u8);
        p.extend_from_slice(&self.session_token.to_le_bytes());
        p.extend_from_slice(&self.reason.0.to_le_bytes());
        p.extend_from_slice(&self.proof);
        system_packet(ProtocolOpCode::SESSION_SIGNAL, priority::URGENT, p)
    }

    pub fn from_packet(packet: &Packet) -> Result<Self> {
        let p = fixed_payload::<SIZE>(packet, "SessionResume")?;
        Ok(Self {
            session_token: u64::from_le_bytes(bytes_at(p, 1)),
            reason: ProtocolReason(u16::from_le_bytes(bytes_at(p, 9))),
            proof: bytes_at(p, 11),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_requests_from_responses_and_other_packets() {
        let message = ResumeMessage { session_token: 0x0102_0304, reason: ProtocolReason(0x0506), proof: [7; 32] };
        let mut packet = message.to_packet(ResumeStage::Response);
        assert_eq!(packet.payload.len(), SIZE);
        assert_eq!(ResumeMessage::from_packet(&packet).unwrap(), message);
        assert!(ResumeMessage::is_stage(&packet, ResumeStage::Response));
        assert!(!ResumeMessage::is_stage(&packet, ResumeStage::Request));

        packet.header.opcode = ProtocolOpCode::SYSTEM_CONTROL.0;
        assert!(!ResumeMessage::is_stage(&packet, ResumeStage::Response));
    }
}
