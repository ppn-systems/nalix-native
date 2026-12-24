use crate::abstractions::networking::protocols::ProtocolReason;
use crate::abstractions::status::{NalixError, Result, StatusCode};
use crate::codec::protocol_frames::{ResumeMessage, ResumeStage};
use crate::codec::security::session_resume_proof::{current_window, request_proof, verify_response};
use crate::sdk::transport::extensions::handshake;
use crate::sdk::transport::internal::core::{Core, Exchange};

/// How [`Session::connect_with_resume`](crate::Session::connect_with_resume) established the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectOutcome {
    /// False when a full handshake was needed.
    pub resumed: bool,
    /// Why the session was not resumed.
    pub reason: ProtocolReason,
}

/// Resumes the session on an open connection. Returns NONE on success, otherwise why it was not resumed. Fails with
/// UNAUTHENTICATED when the server cannot prove that it holds the session key. Matches ResumeSessionAsync.
pub fn resume(core: &Core) -> Result<ProtocolReason> {
    let Some((secret, token)) =
        core.with_state(|s| s.can_resume().then(|| s.secret.clone().map(|key| (key, s.session_token))).flatten())
    else {
        return Ok(ProtocolReason::SESSION_NOT_FOUND);
    };

    let link = core.current_link();
    let proof = request_proof(&secret, token, current_window());
    let request = ResumeMessage { session_token: token, reason: ProtocolReason::NONE, proof };
    let packet = core.stamp(request.to_packet(ResumeStage::Request));
    let is_response = |p: &_| ResumeMessage::is_stage(p, ResumeStage::Response);

    let answer =
        core.negotiate(|| core.exchange(&packet, Exchange::plaintext(core.options.resume_timeout, is_response)));
    let answer = match answer {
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
    core.with_state(|s| s.activate(answer.session_token));
    core.mark_authenticated(link);
    Ok(ProtocolReason::NONE)
}

/// Connects, then resumes the session or runs a full handshake. The host ends a connection whose resume it rejected, so
/// the handshake then uses a fresh one. `epoch` is set by auto-reconnect. Matches ConnectWithResumeDetailedAsync.
pub fn connect_with_resume(core: &Core, epoch: Option<u64>) -> Result<ConnectOutcome> {
    let started = epoch.unwrap_or_else(|| core.epoch());
    core.require_authentication();
    core.connect(epoch)?;
    if core.is_authenticated() {
        return Ok(ConnectOutcome { resumed: true, reason: ProtocolReason::NONE });
    }

    let reason = if !core.options.resume_enabled {
        ProtocolReason::LOCAL_POLICY
    } else if !core.with_state(|s| s.can_resume()) {
        ProtocolReason::SESSION_NOT_FOUND
    } else {
        let fallback = core.options.resume_fallback_to_handshake;
        let _guard = fallback.then(|| core.replace_link());
        let reason = match resume(core) {
            Ok(ProtocolReason::NONE) => return Ok(ConnectOutcome { resumed: true, reason: ProtocolReason::NONE }),
            Ok(ProtocolReason::CANCELLED) => {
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
        core.reopen(started)?;
        reason
    };

    handshake::handshake(core)?;
    Ok(ConnectOutcome { resumed: false, reason })
}
