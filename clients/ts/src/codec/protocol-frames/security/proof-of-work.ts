import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';
import { isAllZero } from '../../security/bytes.js';

/** Serialized size of a POW_CHALLENGE payload: Nonce(32) + Difficulty(1) + TimestampTicks(8) + Mac(32). */
export const POW_CHALLENGE_PAYLOAD_SIZE = 73;
/** Serialized size of a POW_PROOF payload: the challenge fields + Solution(8). */
export const POW_PROOF_PAYLOAD_SIZE = 81;

/** Proof-of-work challenge sent by the host (POW_CHALLENGE, 0x000A). Matches Nalix.Codec ProofOfWorkChallenge. */
export interface ProofOfWorkChallenge {
  nonce: Uint8Array;
  difficulty: number;
  /** int64 ticks, kept as bigint so it is echoed back bit-for-bit. */
  timestampTicks: bigint;
  mac: Uint8Array;
}

export function decodePowChallenge(payload: Uint8Array): ProofOfWorkChallenge {
  if (payload.length < POW_CHALLENGE_PAYLOAD_SIZE) {
    throw new NalixStatus(
      StatusCode.DATA_LOSS,
      `Malformed ProofOfWorkChallenge payload: expected ${POW_CHALLENGE_PAYLOAD_SIZE} bytes, got ${payload.length}`
    );
  }
  const view = new DataView(payload.buffer, payload.byteOffset, payload.byteLength);
  const challenge: ProofOfWorkChallenge = {
    nonce: payload.slice(0, 32),
    difficulty: payload[32],
    timestampTicks: view.getBigInt64(33, true),
    mac: payload.slice(41, 73),
  };
  // Same checks as ProofOfWorkChallenge.Validate on the host.
  if (isAllZero(challenge.nonce) || isAllZero(challenge.mac) || challenge.timestampTicks <= 0n) {
    throw new NalixStatus(StatusCode.DATA_LOSS, 'Malformed ProofOfWorkChallenge packet: Invalid PowChallenge data.');
  }
  return challenge;
}

export function encodePowProof(challenge: ProofOfWorkChallenge, solution: number): Uint8Array {
  const out = new Uint8Array(POW_PROOF_PAYLOAD_SIZE);
  const view = new DataView(out.buffer);
  out.set(challenge.nonce, 0);
  out[32] = challenge.difficulty;
  view.setBigInt64(33, challenge.timestampTicks, true);
  out.set(challenge.mac, 41);
  view.setBigInt64(73, BigInt(solution), true);
  return out;
}
