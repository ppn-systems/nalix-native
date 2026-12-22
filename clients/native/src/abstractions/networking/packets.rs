use crate::abstractions::status::{NalixError, Result, StatusCode};

/// Size of the frame header: opcode (u16) | flags (u8) | priority (u8) | sequence id (u16), little-endian.
pub const HEADER_SIZE: usize = 6;

/// Bits of [`PacketHeader::flags`]. Matches Nalix.Abstractions.Networking.Packets.PacketFlags.
pub mod flags {
    pub const NONE: u8 = 0x00;
    pub const COMPRESSED: u8 = 1 << 1;
    pub const ENCRYPTED: u8 = 1 << 2;
    pub const FRAGMENTED: u8 = 1 << 3;
    pub const RELIABLE: u8 = 1 << 4;
    pub const UNRELIABLE: u8 = 1 << 5;
    pub const ACKNOWLEDGED: u8 = 1 << 6;
    pub const SYSTEM: u8 = 1 << 7;
}

/// Values of [`PacketHeader::priority`]. Matches Nalix.Abstractions.Networking.Packets.PacketPriority.
pub mod priority {
    pub const NONE: u8 = 0x00;
    pub const LOW: u8 = 0x01;
    pub const MEDIUM: u8 = 0x02;
    pub const HIGH: u8 = 0x03;
    pub const URGENT: u8 = 0x04;
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PacketHeader {
    pub opcode: u16,
    pub flags: u8,
    pub priority: u8,
    pub sequence_id: u16,
}

impl PacketHeader {
    pub fn encode(&self) -> [u8; HEADER_SIZE] {
        let opcode = self.opcode.to_le_bytes();
        let sequence = self.sequence_id.to_le_bytes();
        [opcode[0], opcode[1], self.flags, self.priority, sequence[0], sequence[1]]
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let Some(h) = bytes.first_chunk::<HEADER_SIZE>() else {
            return Err(NalixError::new(
                StatusCode::OutOfRange,
                format!("Frame of {} bytes has no header", bytes.len()),
            ));
        };
        Ok(Self {
            opcode: u16::from_le_bytes([h[0], h[1]]),
            flags: h[2],
            priority: h[3],
            sequence_id: u16::from_le_bytes([h[4], h[5]]),
        })
    }
}

/// One application or protocol frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Packet {
    pub header: PacketHeader,
    pub payload: Vec<u8>,
}

impl Packet {
    pub fn new(opcode: u16, payload: impl Into<Vec<u8>>) -> Self {
        Self { header: PacketHeader { opcode, ..Default::default() }, payload: payload.into() }
    }

    pub fn with_flags(mut self, flags: u8) -> Self {
        self.header.flags = flags;
        self
    }

    pub fn with_priority(mut self, priority: u8) -> Self {
        self.header.priority = priority;
        self
    }

    /// Uses an explicit sequence id. Left at 0, the session assigns one.
    pub fn with_sequence_id(mut self, sequence_id: u16) -> Self {
        self.header.sequence_id = sequence_id;
        self
    }

    pub fn opcode(&self) -> u16 {
        self.header.opcode
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(HEADER_SIZE + self.payload.len());
        bytes.extend_from_slice(&self.header.encode());
        bytes.extend_from_slice(&self.payload);
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        Ok(Self { header: PacketHeader::decode(bytes)?, payload: bytes[HEADER_SIZE..].to_vec() })
    }
}
