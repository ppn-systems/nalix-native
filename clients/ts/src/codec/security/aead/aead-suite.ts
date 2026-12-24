import { chacha20 } from '@noble/ciphers/chacha.js';
import { salsa20 } from '@noble/ciphers/salsa.js';
import { CipherSuiteType } from '../../../abstractions/security/cipher-suite-type.js';
import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';
import { nodeChacha20Poly1305 } from './node-chacha20-poly1305.js';
import { POLY1305_TAG_SIZE, streamCipherPoly1305 } from './stream-cipher-poly1305.js';

export { POLY1305_TAG_SIZE };

/** An authenticated cipher. `open` throws when the tag does not verify. */
export interface Aead {
  /** Writes ciphertext || tag to `out`, which is new or has exactly that size, and returns it. */
  seal(key: Uint8Array, nonce: Uint8Array, aad: Uint8Array, plaintext: Uint8Array, out?: Uint8Array): Uint8Array;
  open(key: Uint8Array, nonce: Uint8Array, aad: Uint8Array, ciphertextWithTag: Uint8Array): Uint8Array;
}

/**
 * One authenticated cipher the envelope can carry.
 * Supporting another suite means registering another implementation; the envelope code does not change.
 */
export interface AeadSuite extends Aead {
  readonly type: CipherSuiteType;
  readonly nonceSize: number;
}

/** ChaCha20-Poly1305 in plain JavaScript, as browsers use it. */
export const portableChacha20Poly1305: Aead = streamCipherPoly1305(chacha20);

/** ChaCha20-Poly1305 of the runtime where there is one: on Node.js, not in browsers. Looked for at the first use. */
let chacha20Poly1305: Aead | null = null;
const fastestChacha20Poly1305 = (): Aead =>
  (chacha20Poly1305 ??= nodeChacha20Poly1305(portableChacha20Poly1305) ?? portableChacha20Poly1305);

const chacha20Poly1305Suite: AeadSuite = {
  type: CipherSuiteType.Chacha20Poly1305,
  nonceSize: 12,
  seal: (...args) => fastestChacha20Poly1305().seal(...args),
  open: (...args) => fastestChacha20Poly1305().open(...args),
};

/**
 * Salsa20-Poly1305 as Nalix.Codec.Security.Aead.Salsa20Poly1305 defines it: Salsa20 with an 8-byte nonce and the
 * MAC of RFC 8439 (not NaCl secretbox).
 */
const salsa20Poly1305Suite: AeadSuite = {
  type: CipherSuiteType.Salsa20Poly1305,
  nonceSize: 8,
  ...streamCipherPoly1305(salsa20),
};

const suites: ReadonlyMap<CipherSuiteType, AeadSuite> = new Map(
  [chacha20Poly1305Suite, salsa20Poly1305Suite].map((s) => [s.type, s])
);

/** Whether `type` is an authenticated suite this SDK implements. The host negotiates the same two. */
export function isSupportedCipherSuite(type: CipherSuiteType): boolean {
  return suites.has(type);
}

export function getAeadSuite(type: CipherSuiteType): AeadSuite {
  const suite = suites.get(type);
  if (!suite) {
    throw new NalixStatus(StatusCode.UNIMPLEMENTED, `Unsupported cipher suite: ${CipherSuiteType[type] ?? type}`);
  }
  return suite;
}
