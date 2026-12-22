import { keccak_256 } from '@noble/hashes/sha3.js';
import { hmac } from '@noble/hashes/hmac.js';
import { concatBytes, constantTimeEquals } from './bytes.js';

/** Width of the time window a resume proof is bound to (SEC-16). */
const WINDOW_SECONDS = 30;

/**
 * Domain separator of the server's response proof (Nalix 14.4.4+). It keeps a response proof apart from a request
 * proof: without it, an attacker who does not know the secret could reflect the client's own proof back.
 */
const RESPONSE_LABEL = new TextEncoder().encode('nalix.resume.response');

function currentWindow(): bigint {
  return BigInt(Math.floor(Date.now() / 1000 / WINDOW_SECONDS));
}

function tokenAndWindow(sessionToken: bigint, timeWindow: bigint): Uint8Array {
  const msg = new Uint8Array(16);
  const view = new DataView(msg.buffer);
  view.setBigUint64(0, sessionToken, true);
  view.setBigInt64(8, timeWindow, true);
  return msg;
}

/**
 * Client request proof of possession: HMAC-Keccak256(Secret, SessionToken || TimeWindow).
 */
export function computeResumeProof(secret: Uint8Array, sessionToken: bigint, timeWindow?: bigint): Uint8Array {
  return hmac(keccak_256, secret, tokenAndWindow(sessionToken, timeWindow ?? currentWindow()));
}

/**
 * Server response proof: HMAC-Keccak256(Secret, "nalix.resume.response" || NewToken || TimeWindow).
 * Matches SessionResumeProof.ComputeResponse on the host.
 */
export function computeResumeResponseProof(secret: Uint8Array, newToken: bigint, timeWindow?: bigint): Uint8Array {
  return hmac(
    keccak_256,
    secret,
    concatBytes(RESPONSE_LABEL, tokenAndWindow(newToken, timeWindow ?? currentWindow()))
  );
}

/**
 * Verifies the server's response proof against the previous, current and next window to absorb clock skew.
 */
export function verifyResumeResponseProof(secret: Uint8Array, newToken: bigint, proof: Uint8Array): boolean {
  const now = currentWindow();
  let valid = false;
  for (const window of [now - 1n, now, now + 1n]) {
    valid = constantTimeEquals(proof, computeResumeResponseProof(secret, newToken, window)) || valid;
  }
  return valid;
}
