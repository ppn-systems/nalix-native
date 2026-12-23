import { chacha20poly1305 } from '@noble/ciphers/chacha.js';
import { salsa20 } from '@noble/ciphers/salsa.js';
import { poly1305 } from '@noble/ciphers/_poly1305.js';
import { CipherSuiteType } from '../../../abstractions/security/cipher-suite-type.js';
import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';
import { concatBytes, constantTimeEquals } from '../bytes.js';

export const POLY1305_TAG_SIZE = 16;

/**
 * One authenticated cipher the envelope can carry. `open` throws when the tag does not verify.
 * Supporting another suite means registering another implementation; the envelope code does not change.
 */
export interface AeadSuite {
  readonly type: CipherSuiteType;
  readonly nonceSize: number;
  /** Returns ciphertext || tag. */
  seal(key: Uint8Array, nonce: Uint8Array, aad: Uint8Array, plaintext: Uint8Array): Uint8Array;
  open(key: Uint8Array, nonce: Uint8Array, aad: Uint8Array, ciphertextWithTag: Uint8Array): Uint8Array;
}

const chacha20Poly1305Suite: AeadSuite = {
  type: CipherSuiteType.Chacha20Poly1305,
  nonceSize: 12,
  seal: (key, nonce, aad, plaintext) => chacha20poly1305(key, nonce, aad).encrypt(plaintext),
  open: (key, nonce, aad, data) => chacha20poly1305(key, nonce, aad).decrypt(data),
};

/** AAD || pad16 || ciphertext || pad16 || len(AAD) u64 LE || len(ciphertext) u64 LE, as in RFC 8439. */
function poly1305Tag(polyKey: Uint8Array, aad: Uint8Array, ciphertext: Uint8Array): Uint8Array {
  const pad = (length: number): Uint8Array => new Uint8Array((16 - (length % 16)) % 16);
  const lengths = new Uint8Array(16);
  const view = new DataView(lengths.buffer);
  view.setBigUint64(0, BigInt(aad.length), true);
  view.setBigUint64(8, BigInt(ciphertext.length), true);
  return poly1305(concatBytes(aad, pad(aad.length), ciphertext, pad(ciphertext.length), lengths), polyKey);
}

/**
 * Salsa20-Poly1305 as Nalix.Codec.Security.Aead.Salsa20Poly1305 defines it: Salsa20 with an 8-byte nonce, block 0
 * for the one-time Poly1305 key, payload from block 1, and the RFC 8439 MAC transcript (not NaCl secretbox).
 */
const salsa20Poly1305Suite: AeadSuite = {
  type: CipherSuiteType.Salsa20Poly1305,
  nonceSize: 8,
  seal(key, nonce, aad, plaintext) {
    const polyKey = salsa20(key, nonce, new Uint8Array(32), undefined, 0);
    const ciphertext = salsa20(key, nonce, plaintext, undefined, 1);
    try {
      return concatBytes(ciphertext, poly1305Tag(polyKey, aad, ciphertext));
    } finally {
      polyKey.fill(0);
    }
  },
  open(key, nonce, aad, data) {
    const ciphertext = data.subarray(0, data.length - POLY1305_TAG_SIZE);
    const polyKey = salsa20(key, nonce, new Uint8Array(32), undefined, 0);
    try {
      if (!constantTimeEquals(poly1305Tag(polyKey, aad, ciphertext), data.subarray(data.length - POLY1305_TAG_SIZE))) {
        throw new Error('invalid tag');
      }
    } finally {
      polyKey.fill(0);
    }
    return salsa20(key, nonce, ciphertext, undefined, 1);
  },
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
