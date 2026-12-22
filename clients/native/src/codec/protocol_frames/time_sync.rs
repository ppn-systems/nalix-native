use super::{bytes_at, fixed_payload, system_packet};
use crate::abstractions::networking::packets::{priority, Packet};
use crate::abstractions::networking::protocols::{ControlType, ProtocolOpCode};
use crate::abstractions::status::Result;

/// SYSTEM_TIMESYNC payload: type (u8) | Unix time in milliseconds (i64 LE) | monotonic ticks (i64 LE).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeSync {
    pub control_type: ControlType,
    pub unix_ms: i64,
    pub mono_ticks: i64,
}

impl TimeSync {
    pub fn is_type(packet: &Packet, control_type: ControlType) -> bool {
        packet.opcode() == ProtocolOpCode::SYSTEM_TIMESYNC.0 && packet.payload.first() == Some(&control_type.0)
    }

    pub fn to_packet(self) -> Packet {
        let mut p = vec![self.control_type.0];
        p.extend_from_slice(&self.unix_ms.to_le_bytes());
        p.extend_from_slice(&self.mono_ticks.to_le_bytes());
        system_packet(ProtocolOpCode::SYSTEM_TIMESYNC, priority::HIGH, p)
    }

    pub fn from_packet(packet: &Packet) -> Result<Self> {
        let p = fixed_payload::<17>(packet, "TimeSync")?;
        Ok(Self {
            control_type: ControlType(p[0]),
            unix_ms: i64::from_le_bytes(bytes_at(p, 1)),
            mono_ticks: i64::from_le_bytes(bytes_at(p, 9)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_types_and_other_packets_apart() {
        let message = TimeSync { control_type: ControlType::TIMESYNCRESPONSE, unix_ms: -2, mono_ticks: 0x0102_0304 };
        let mut packet = message.to_packet();
        assert_eq!(TimeSync::from_packet(&packet).unwrap(), message);
        assert!(TimeSync::is_type(&packet, ControlType::TIMESYNCRESPONSE));
        assert!(!TimeSync::is_type(&packet, ControlType::TIMESYNCREQUEST));

        packet.header.opcode = ProtocolOpCode::SYSTEM_CONTROL.0;
        assert!(!TimeSync::is_type(&packet, ControlType::TIMESYNCRESPONSE));
    }
}
