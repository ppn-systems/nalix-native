use std::time::Duration;

use crate::abstractions::networking::packets::Packet;
use crate::abstractions::networking::protocols::{ControlType, ProtocolReason};
use crate::abstractions::security::CipherSuiteType;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::codec::protocol_frames::ControlMessage;
use crate::codec::security::aead;
use crate::codec::security::handshake_x25519::rekey_secret;
use crate::sdk::transport::internal::core::{Core, Exchange};
use crate::sdk::transport::SessionState;

/// Sends `request` under the current key and cipher and applies `switch` before any later frame is encrypted.
///
/// The host switches when it reads the request, so every later frame uses the new setting on both sides. When the
/// acknowledgement is lost the switch stays: the host has made it already. The call still fails.
fn switch_over(
    core: &Core,
    request: ControlMessage,
    ack: ControlType,
    timeout: Duration,
    switch: impl FnOnce(&mut SessionState) + 'static,
) -> Result<()> {
    let packet = core.stamp(request.to_packet());
    let sequence_id = packet.header.sequence_id;
    let is_ack = move |p: &Packet| {
        p.header.sequence_id == sequence_id && ControlMessage::from_packet(p).is_some_and(|c| c.control_type == ack)
    };
    let exchange = Exchange {
        encrypt: Some(true), // the host refuses these in plaintext
        predicate: Some(Box::new(is_ack)),
        after_send: Box::new(switch),
        ..Exchange::new(timeout)
    };
    core.exchange(&packet, exchange).map(drop)
}

fn require_encryption(state: &SessionState) -> Result<&[u8; 32]> {
    match &state.secret {
        Some(secret) if state.encryption_enabled => Ok(secret),
        _ => Err(NalixError::new(StatusCode::FailedPrecondition, "The session is not encrypted")),
    }
}

/// Moves to the next session key and restarts the sequence counters. Matches RekeyExtensions.RekeyAsync.
pub fn rekey(core: &Core, timeout: Duration) -> Result<()> {
    core.with_state(|s| require_encryption(s).map(drop))?;
    let request = ControlMessage::new(ControlType::SESSION_REKEY, ProtocolReason::NONE);
    switch_over(core, request, ControlType::SESSION_REKEY_ACK, timeout, |state| {
        // Derived from the key the request was sent under, whichever that was.
        if let Some(next) = state.secret.as_deref().map(rekey_secret) {
            state.rotate_key(next);
        }
    })
}

/// Switches to another authenticated cipher suite. Matches CipherExtensions.UpdateCipherAsync: the suite travels in the
/// reason field.
pub fn update_cipher(core: &Core, suite: CipherSuiteType, timeout: Duration) -> Result<()> {
    aead::suite(suite)?; // refuse what this side could not decrypt afterwards
    core.with_state(|s| require_encryption(s).map(drop))?;
    let request = ControlMessage::new(ControlType::CIPHER_UPDATE, ProtocolReason(u16::from(suite.0)));
    switch_over(core, request, ControlType::CIPHER_UPDATE_ACK, timeout, move |state| state.suite = suite)
}
