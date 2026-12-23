use std::ptr;

use crate::abstractions::networking::packets::Packet;

/// `nalix_packet_t`
#[repr(C)]
pub struct NalixPacket {
    pub opcode: u16,
    pub sequence_id: u16,
    pub flags: u8,
    pub priority: u8,
    pub payload: *const u8,
    pub payload_len: usize,
    /// The packet behind `payload` when the caller owns it, else null.
    owner: *mut Packet,
}

impl NalixPacket {
    fn view(packet: &Packet, owner: *mut Packet) -> Self {
        Self {
            opcode: packet.header.opcode,
            sequence_id: packet.header.sequence_id,
            flags: packet.header.flags,
            priority: packet.header.priority,
            payload: packet.payload.as_ptr(),
            payload_len: packet.payload.len(),
            owner,
        }
    }

    /// Valid as long as `packet`.
    pub(super) fn borrowed(packet: &Packet) -> Self {
        Self::view(packet, ptr::null_mut())
    }

    /// Valid until `nalix_packet_free`.
    pub(super) fn owned(packet: Packet) -> Self {
        let owner = Box::into_raw(Box::new(packet));
        // SAFETY: `owner` was just created from a Box.
        Self::view(unsafe { &*owner }, owner)
    }
}

/// Frees the payload of a packet returned by `nalix_session_request` and clears it. Harmless to repeat.
///
/// # Safety
/// `packet` must be null or point to a packet this library filled in or that is zeroed.
#[no_mangle]
pub unsafe extern "C" fn nalix_packet_free(packet: *mut NalixPacket) {
    if let Some(packet) = unsafe { packet.as_mut() } {
        let owner = std::mem::replace(&mut packet.owner, ptr::null_mut());
        packet.payload = ptr::null();
        packet.payload_len = 0;
        if !owner.is_null() {
            drop(unsafe { Box::from_raw(owner) });
        }
    }
}
