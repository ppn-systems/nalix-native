use crate::abstractions::networking::protocols::ProtocolReason;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::codec::protocol_frames::{ResumeMessage, ResumeStage};
use crate::codec::security::session_resume_proof::{current_window, request_proof, verify_response};
use crate::sdk::transport::extensions::handshake::{self, NewlyTrusted};
use crate::sdk::transport::internal::caller::Caller;
use crate::sdk::transport::internal::core::Exchange;

/// How [`Session::connect_with_resume`](crate::Session::connect_with_resume) established the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectOutcome {
    /// False when a full handshake was needed: the server does not know who you are. True also when the session was
    /// authenticated already.
    pub resumed: bool,
    /// Why the session was not resumed.
    pub reason: ProtocolReason,
}

/// Resumes the session on an open connection, unless that is authenticated already. Returns NONE on success, otherwise
/// why it was not resumed. Fails with UNAUTHENTICATED when the server cannot prove that it holds the session key. Matches
/// ResumeSessionAsync.
pub fn resume(caller: Caller) -> Result<ProtocolReason> {
    let _turn = caller.take_turn(caller.epoch(), Some(caller.options.connect_timeout), false)?;
    if caller.is_authenticated() {
        return Ok(ProtocolReason::NONE);
    }
    negotiate(caller)
}

/// The resume itself, for a caller whose turn it is.
fn negotiate(caller: Caller) -> Result<ProtocolReason> {
    let Some((secret, token)) =
        caller.with_state(|s| s.can_resume().then(|| s.secret.clone().map(|key| (key, s.session_token))).flatten())
    else {
        return Ok(ProtocolReason::SESSION_NOT_FOUND);
    };

    let link = caller.begin_authentication();
    let proof = request_proof(&secret, token, current_window());
    let request = ResumeMessage { session_token: token, reason: ProtocolReason::NONE, proof };
    let packet = caller.stamp(request.to_packet(ResumeStage::Request));
    let is_response = |p: &_| ResumeMessage::is_stage(p, ResumeStage::Response);

    let answer = match caller.exchange(&packet, Exchange::plaintext(caller.options.resume_timeout, is_response)) {
        Ok(answer) => ResumeMessage::from_packet(&answer)?,
        Err(e) if e.code == StatusCode::DeadlineExceeded => return Ok(ProtocolReason::TIMEOUT),
        Err(e) if e.code == StatusCode::Cancelled => return Ok(ProtocolReason::CANCELLED),
        Err(e) if e.code == StatusCode::Unavailable => return Ok(ProtocolReason::NETWORK_ERROR),
        Err(e) => return Err(e),
    };
    if answer.reason != ProtocolReason::NONE {
        return Ok(answer.reason);
    }
    if !verify_response(&secret, answer.session_token, &answer.proof) {
        return Err(NalixError::new(StatusCode::Unauthenticated, "The server's resume proof is invalid"));
    }
    caller.with_state(|s| s.activate(answer.session_token));
    caller.mark_authenticated(link);
    Ok(ProtocolReason::NONE)
}

/// Connects, then resumes the session or runs a full handshake. The host ends a connection whose resume it rejected, so
/// the handshake then uses a fresh one. `epoch` is set by auto-reconnect. Matches ConnectWithResumeDetailedAsync.
pub fn connect_with_resume(caller: Caller, epoch: Option<u64>) -> Result<ConnectOutcome> {
    let (outcome, trusted) = {
        // The recovery waits as long as it takes; the turns of others end.
        let patience = if epoch.is_none() { Some(caller.options.connect_timeout) } else { None };
        let epoch = epoch.unwrap_or_else(|| caller.epoch());
        let _turn = caller.take_turn(epoch, patience, true)?;
        authenticate(caller, epoch)?
    };
    handshake::report(&caller, trusted);
    Ok(outcome)
}

fn authenticate(caller: Caller, epoch: u64) -> Result<(ConnectOutcome, NewlyTrusted)> {
    let resumed = ConnectOutcome { resumed: true, reason: ProtocolReason::NONE };
    caller.connect(Some(epoch))?;
    if caller.is_authenticated() {
        return Ok((resumed, None));
    }
    if caller.is_spent() {
        let _guard = caller.replace_link();
        caller.reopen(epoch)?;
    }

    let reason = if !caller.options.resume_enabled {
        ProtocolReason::LOCAL_POLICY
    } else if !caller.with_state(|s| s.can_resume()) {
        ProtocolReason::SESSION_NOT_FOUND
    } else {
        let fallback = caller.options.resume_fallback_to_handshake;
        let _guard = fallback.then(|| caller.replace_link());
        let reason = match negotiate(caller) {
            Ok(ProtocolReason::NONE) => return Ok((resumed, None)),
            Ok(ProtocolReason::CANCELLED) => {
                caller.check()?;
                // disconnect() was called: reopening the connection would undo it.
                return Err(NalixError::new(StatusCode::Cancelled, "Disconnected during resume")
                    .with_reason(ProtocolReason::CANCELLED));
            }
            Ok(reason) if fallback => reason,
            Ok(reason) => {
                let text = format!("Session resume failed: {reason:?}");
                return Err(NalixError::new(StatusCode::Unavailable, text).with_reason(reason));
            }
            Err(_) if fallback => ProtocolReason::NETWORK_ERROR,
            Err(error) => return Err(error),
        };
        caller.reopen(epoch)?;
        reason
    };

    let (_, trusted) = handshake::negotiate(caller)?;
    Ok((ConnectOutcome { resumed: false, reason }, trusted))
}
