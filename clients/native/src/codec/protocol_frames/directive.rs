use super::{bytes_at, fixed_payload};
use crate::abstractions::networking::packets::Packet;
use crate::abstractions::networking::protocols::{
    ControlFlags, ControlType, ProtocolAdvice, ProtocolOpCode, ProtocolReason,
};
use crate::abstractions::status::{NalixError, Result, StatusCode, StatusDetails};

const SIZE: usize = 15;

/// SYSTEM_DIRECTIVE payload: type (u8) | reason (u16) | advice (u8) | flags (u8) | arg0 (u32) | arg1 (u32) | arg2 (u16).
/// In a FAIL directive arg0 is the refused opcode (0 = not stated), arg1 the wait before a retry in milliseconds
/// (0 = no hint) and arg2 the remaining credit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Directive {
    pub control_type: ControlType,
    pub reason: ProtocolReason,
    pub advice: ProtocolAdvice,
    pub flags: ControlFlags,
    pub arg0: u32,
    pub arg1: u32,
    pub arg2: u16,
}

impl Directive {
    pub fn is_directive(packet: &Packet) -> bool {
        packet.opcode() == ProtocolOpCode::SYSTEM_DIRECTIVE.0
    }

    pub fn from_packet(packet: &Packet) -> Result<Self> {
        let p = fixed_payload::<SIZE>(packet, "Directive")?;
        Ok(Self {
            control_type: ControlType(p[0]),
            reason: ProtocolReason(u16::from_le_bytes(bytes_at(p, 1))),
            advice: ProtocolAdvice(p[3]),
            flags: ControlFlags(p[4]),
            arg0: u32::from_le_bytes(bytes_at(p, 5)),
            arg1: u32::from_le_bytes(bytes_at(p, 9)),
            arg2: u16::from_le_bytes(bytes_at(p, 13)),
        })
    }

    pub fn to_payload(self) -> Vec<u8> {
        let mut p = Vec::with_capacity(SIZE);
        p.push(self.control_type.0);
        p.extend_from_slice(&self.reason.0.to_le_bytes());
        p.extend_from_slice(&[self.advice.0, self.flags.0]);
        p.extend_from_slice(&self.arg0.to_le_bytes());
        p.extend_from_slice(&self.arg1.to_le_bytes());
        p.extend_from_slice(&self.arg2.to_le_bytes());
        p
    }

    /// Whether this is the server's refusal of the request with this opcode.
    pub fn rejects(&self, opcode: u16) -> bool {
        self.control_type == ControlType::FAIL && (self.arg0 == 0 || self.arg0 == u32::from(opcode))
    }

    /// The error a refused request fails with.
    pub fn to_error(self) -> NalixError {
        use ProtocolReason as R;
        let transient = self.flags.contains(ControlFlags::IS_TRANSIENT);
        let code = match self.reason {
            R::RATE_LIMITED
            | R::THROTTLED
            | R::OVERLOADED
            | R::RESOURCE_LIMIT
            | R::CONNECTION_LIMIT
            | R::CREDIT_EXHAUSTED
            | R::WINDOW_EXCEEDED
            | R::SLOW_CONSUMER => StatusCode::ResourceExhausted,
            R::UNAUTHENTICATED | R::TOKEN_EXPIRED | R::TOKEN_REVOKED => StatusCode::Unauthenticated,
            R::UNAUTHORIZED | R::FORBIDDEN => StatusCode::PermissionDenied,
            R::TIMEOUT => StatusCode::DeadlineExceeded,
            R::SERVER_SHUTDOWN | R::SERVICE_UNAVAILABLE | R::MAINTENANCE => StatusCode::Unavailable,
            _ if transient => StatusCode::Unavailable,
            _ => StatusCode::Aborted,
        };
        NalixError {
            code,
            message: format!("Server rejected the request: {:?} (advice {:?})", self.reason, self.advice),
            details: StatusDetails {
                reason: self.reason,
                advice: Some(self.advice),
                transient,
                retry_after_ms: self.arg1,
                credit: self.arg2,
                close_code: None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_its_opcode_makes_a_directive() {
        assert!(Directive::is_directive(&Packet::new(ProtocolOpCode::SYSTEM_DIRECTIVE.0, [0; SIZE])));
        assert!(!Directive::is_directive(&Packet::new(ProtocolOpCode::SYSTEM_CONTROL.0, [0; SIZE])));
    }

    #[test]
    fn refusals_map_to_status_codes() {
        use ProtocolReason as R;
        use StatusCode::*;
        let cases: [(&[R], StatusCode); 6] = [
            (
                &[
                    R::RATE_LIMITED,
                    R::THROTTLED,
                    R::OVERLOADED,
                    R::RESOURCE_LIMIT,
                    R::CONNECTION_LIMIT,
                    R::CREDIT_EXHAUSTED,
                    R::WINDOW_EXCEEDED,
                    R::SLOW_CONSUMER,
                ],
                ResourceExhausted,
            ),
            (&[R::UNAUTHENTICATED, R::TOKEN_EXPIRED, R::TOKEN_REVOKED], Unauthenticated),
            (&[R::UNAUTHORIZED, R::FORBIDDEN], PermissionDenied),
            (&[R::TIMEOUT], DeadlineExceeded),
            (&[R::SERVER_SHUTDOWN, R::SERVICE_UNAVAILABLE, R::MAINTENANCE], Unavailable),
            (&[R::NONE, R::INTERNAL_ERROR], Aborted),
        ];
        for (reasons, code) in cases {
            for reason in reasons {
                assert_eq!(refusal(*reason, ControlFlags::NONE).to_error().code, code, "{reason:?}");
            }
        }
        let transient = refusal(R::INTERNAL_ERROR, ControlFlags::IS_TRANSIENT).to_error();
        assert_eq!((transient.code, transient.details.transient), (Unavailable, true));
    }

    #[test]
    fn keeps_every_field_and_refuses_short_payloads() {
        let directive = refusal(ProtocolReason::RATE_LIMITED, ControlFlags::IS_TRANSIENT);
        let payload = directive.to_payload();
        assert_eq!(payload.len(), SIZE);
        let packet = |payload: &[u8]| Packet::new(ProtocolOpCode::SYSTEM_DIRECTIVE.0, payload);
        assert_eq!(Directive::from_packet(&packet(&payload)).unwrap(), directive);
        assert_eq!(Directive::from_packet(&packet(&payload[1..])).unwrap_err().code, StatusCode::DataLoss);
        let error = directive.to_error();
        assert_eq!((error.details.retry_after_ms, error.details.credit), (70_000, 9));
        assert_eq!(error.details.advice, Some(ProtocolAdvice::RETRY));
    }

    #[test]
    fn rejects_only_the_opcode_it_names() {
        let named = refusal(ProtocolReason::FORBIDDEN, ControlFlags::NONE);
        assert!(named.rejects(0x0102) && !named.rejects(0x0103));
        assert!(Directive { arg0: 0, ..named }.rejects(0x0103), "0 names no opcode");
        assert!(!Directive { control_type: ControlType::NOTICE, ..named }.rejects(0x0102));
    }

    fn refusal(reason: ProtocolReason, flags: ControlFlags) -> Directive {
        let (control_type, advice) = (ControlType::FAIL, ProtocolAdvice::RETRY);
        Directive { control_type, reason, advice, flags, arg0: 0x0102, arg1: 70_000, arg2: 9 }
    }
}
