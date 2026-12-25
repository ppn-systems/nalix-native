use std::time::Duration;

use crate::abstractions::networking::packets::Packet;
use crate::abstractions::networking::protocols::{ControlType, ProtocolReason};
use crate::abstractions::security::CipherSuiteType;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::codec::protocol_frames::ControlMessage;
use crate::codec::security::aead;
use crate::codec::security::handshake_x25519::rekey_secret;
use crate::sdk::transport::internal::caller::Caller;
use crate::sdk::transport::internal::core::Exchange;
use crate::sdk::transport::SessionState;

/// Sends `request` under the current key and cipher and applies `switch` before any later frame is encrypted.
///
/// Later frames wait for the acknowledgement, see [`Exchange::switch`]. When that does not arrive in time the switch
/// stays: on an ordered connection the host makes it sooner or later. The call still fails.
fn switch_over(
    caller: Caller,
    request: ControlMessage,
    ack: ControlType,
    timeout: Duration,
    switch: impl FnOnce(&mut SessionState) + 'static,
) -> Result<()> {
    let packet = caller.stamp(request.to_packet());
    let sequence_id = packet.header.sequence_id;
    let is_ack = move |p: &Packet| {
        p.header.sequence_id == sequence_id && ControlMessage::from_packet(p).is_some_and(|c| c.control_type == ack)
    };
    let exchange = Exchange {
        encrypt: Some(true), // the host refuses these in plaintext
        predicate: Some(Box::new(is_ack)),
        switch: Some(Box::new(switch)),
        ..Exchange::new(timeout)
    };
    caller.exchange(&packet, exchange).map(drop)
}

fn require_encryption(state: &SessionState) -> Result<&[u8; 32]> {
    match &state.secret {
        Some(secret) if state.encryption_enabled => Ok(secret),
        _ => Err(NalixError::new(StatusCode::FailedPrecondition, "The session is not encrypted")),
    }
}

/// Moves to the next session key and restarts the sequence counters. Matches RekeyExtensions.RekeyAsync.
pub fn rekey(caller: Caller, timeout: Duration) -> Result<()> {
    caller.with_state(|s| require_encryption(s).map(drop))?;
    let request = ControlMessage::new(ControlType::SESSION_REKEY, ProtocolReason::NONE);
    switch_over(caller, request, ControlType::SESSION_REKEY_ACK, timeout, |state| {
        // Derived from the key the request was sent under, whichever that was.
        if let Some(next) = state.secret.as_deref().map(rekey_secret) {
            state.rotate_key(next);
        }
    })
}

/// Switches to another authenticated cipher suite. Matches CipherExtensions.UpdateCipherAsync: the suite travels in the
/// reason field.
pub fn update_cipher(caller: Caller, suite: CipherSuiteType, timeout: Duration) -> Result<()> {
    aead::suite(suite)?; // refuse what this side could not decrypt afterwards
    caller.with_state(|s| require_encryption(s).map(drop))?;
    let request = ControlMessage::new(ControlType::CIPHER_UPDATE, ProtocolReason(u16::from(suite.0)));
    switch_over(caller, request, ControlType::CIPHER_UPDATE_ACK, timeout, move |state| {
        state.suite = suite;
        state.suite_unconfirmed = true;
    })
}
