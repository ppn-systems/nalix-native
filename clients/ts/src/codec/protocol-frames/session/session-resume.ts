import { ProtocolReason } from '../../../abstractions/networking/protocols/index.js';
import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';

/**
 * Identifies the stage of a session management operation (SESSION_SIGNAL).
 * Matches Nalix.Codec.ProtocolFrames.SessionResumeStage.
 */
export enum SessionResumeStage {
  NONE = 0x00,
  REQUEST = 0x01,
  RESPONSE = 0x02,
}

/** Serialized size of a SESSION_SIGNAL payload. */
export const SESSION_RESUME_PAYLOAD_SIZE = 43;

/** A decoded SESSION_SIGNAL payload. Matches Nalix.Codec.ProtocolFrames.SessionResume. */
export interface ResumeMessage {
  stage: SessionResumeStage;
  sessionToken: bigint;
  reason: ProtocolReason;
  proof: Uint8Array;
}

/**
 * Encodes a 43-byte SESSION_SIGNAL payload.
 * Byte Layout:
 *   [0]:    Stage (uint8, 0x01 = REQUEST, 0x02 = RESPONSE)
 *   [1..8]: SessionToken (uint64 Little-Endian)
 *   [9..10]: Reason (uint16 Little-Endian ProtocolReason)
 *   [11..42]: Proof (32 bytes HMAC-Keccak256)
 */
export function encodeResumePayload(
  stage: SessionResumeStage,
  sessionToken: bigint,
  reason: ProtocolReason,
  proof: Uint8Array
): Uint8Array {
  const payload = new Uint8Array(SESSION_RESUME_PAYLOAD_SIZE);
  const view = new DataView(payload.buffer);
  payload[0] = stage;
  view.setBigUint64(1, sessionToken, true);
  view.setUint16(9, reason, true);
  if (proof.length >= 32) {
    payload.set(proof.subarray(0, 32), 11);
  }
  return payload;
}

/** Decodes a 43-byte SESSION_SIGNAL payload. */
export function decodeResumePayload(payload: Uint8Array): ResumeMessage {
  if (payload.length < SESSION_RESUME_PAYLOAD_SIZE) {
    throw new NalixStatus(
      StatusCode.INVALID_ARGUMENT,
      `SessionResume payload too small: expected ${SESSION_RESUME_PAYLOAD_SIZE}, got ${payload.length}`
    );
  }
  const view = new DataView(payload.buffer, payload.byteOffset, payload.byteLength);
  return {
    stage: payload[0] as SessionResumeStage,
    sessionToken: view.getBigUint64(1, true),
    reason: view.getUint16(9, true) as ProtocolReason,
    proof: payload.subarray(11, 43),
  };
}
