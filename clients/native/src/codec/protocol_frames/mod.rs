//! The framework's own frames. Counterpart of Nalix.Codec.ProtocolFrames.

mod control;
mod directive;
mod proof_of_work;
mod session_resume;
mod time_sync;

pub use control::ControlMessage;
pub use directive::Directive;
pub use proof_of_work::ProofOfWorkChallenge;
pub use session_resume::{ResumeMessage, ResumeStage};
pub use time_sync::TimeSync;

use crate::abstractions::networking::packets::{flags, Packet};
use crate::abstractions::networking::protocols::ProtocolOpCode;
use crate::abstractions::status::{NalixError, Result, StatusCode};

/// Builds a frame with the SYSTEM flag.
pub(crate) fn system_packet(opcode: ProtocolOpCode, priority: u8, payload: impl Into<Vec<u8>>) -> Packet {
    Packet::new(opcode.0, payload).with_flags(flags::SYSTEM).with_priority(priority)
}

/// The first `N` bytes of a payload, or DATA_LOSS when it is shorter.
pub(crate) fn fixed_payload<'a, const N: usize>(packet: &'a Packet, name: &str) -> Result<&'a [u8; N]> {
    packet.payload.first_chunk::<N>().ok_or_else(|| {
        NalixError::new(
            StatusCode::DataLoss,
            format!("Malformed {name}: expected {N} bytes, got {}", packet.payload.len()),
        )
    })
}

/// Copies `N` bytes at `at`. The caller has checked the length.
pub(crate) fn bytes_at<const N: usize>(bytes: &[u8], at: usize) -> [u8; N] {
    let mut out = [0u8; N];
    out.copy_from_slice(&bytes[at..at + N]);
    out
}
