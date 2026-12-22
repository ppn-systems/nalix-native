use super::system_packet;
use crate::abstractions::networking::packets::{priority, Packet};
use crate::abstractions::networking::protocols::{ControlType, ProtocolOpCode, ProtocolReason};

/// SYSTEM_CONTROL payload: reason (u16 LE) | type (u8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlMessage {
    pub control_type: ControlType,
    pub reason: ProtocolReason,
}

impl ControlMessage {
    pub fn new(control_type: ControlType, reason: ProtocolReason) -> Self {
        Self { control_type, reason }
    }

    pub fn to_packet(self) -> Packet {
        let [low, high] = self.reason.0.to_le_bytes();
        system_packet(ProtocolOpCode::SYSTEM_CONTROL, priority::HIGH, [low, high, self.control_type.0])
    }

    /// Reads `packet`, or returns None when it is another frame or truncated.
    pub fn from_packet(packet: &Packet) -> Option<Self> {
        match packet.payload[..] {
            [low, high, control_type, ..] if packet.opcode() == ProtocolOpCode::SYSTEM_CONTROL.0 => {
                Some(Self::new(ControlType(control_type), ProtocolReason(u16::from_le_bytes([low, high]))))
            }
            _ => None,
        }
    }
}
