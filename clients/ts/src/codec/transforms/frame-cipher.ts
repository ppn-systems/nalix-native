import { CipherSuiteType } from '../../abstractions/security/cipher-suite-type.js';
import { NalixStatus, StatusCode } from '../../abstractions/nalix-status.js';
import { POLY1305_TAG_SIZE, getAeadSuite } from '../security/aead/aead-suite.js';
import { concatBytes } from '../security/bytes.js';
import { ENVELOPE_HEADER_SIZE, ENVELOPE_VERSION, EnvelopeHeader } from '../security/envelope-header.js';

/**
 * Envelope encryption & decryption engine matching Nalix FrameCipher / AeadEngine.
 *
 * Envelope: Header (12B) || Nonce || Ciphertext || Tag (16B). AAD: Header || Nonce || userAad.
 */
export class FrameCipher {
  public static encrypt(
    plaintext: Uint8Array,
    key: Uint8Array,
    seq: number,
    algorithm: CipherSuiteType = CipherSuiteType.Chacha20Poly1305,
    userAad: Uint8Array = new Uint8Array(0)
  ): Uint8Array {
    requireKey(key, 'Encryption');
    const suite = getAeadSuite(algorithm);

    const nonce = crypto.getRandomValues(new Uint8Array(suite.nonceSize));
    const header = new Uint8Array(ENVELOPE_HEADER_SIZE);
    new EnvelopeHeader(ENVELOPE_VERSION, algorithm, 0, suite.nonceSize, seq).encode(header, 0);

    return concatBytes(header, nonce, suite.seal(key, nonce, concatBytes(header, nonce, userAad), plaintext));
  }

  public static decrypt(
    envelope: Uint8Array,
    key: Uint8Array,
    userAad: Uint8Array = new Uint8Array(0)
  ): { plaintext: Uint8Array; seq: number; algorithm: CipherSuiteType } {
    requireKey(key, 'Decryption');

    if (envelope.length < ENVELOPE_HEADER_SIZE + POLY1305_TAG_SIZE) {
      throw new NalixStatus(StatusCode.OUT_OF_RANGE, 'Envelope buffer too short for AEAD parsing');
    }
    const header = EnvelopeHeader.decode(envelope, 0);
    const suite = getAeadSuite(header.type);
    if (header.nonceLen !== suite.nonceSize) {
      throw new NalixStatus(StatusCode.INVALID_ARGUMENT, `Invalid nonce length ${header.nonceLen} for cipher suite ${header.type}`);
    }
    const nonceEnd = ENVELOPE_HEADER_SIZE + suite.nonceSize;
    if (envelope.length < nonceEnd + POLY1305_TAG_SIZE) {
      throw new NalixStatus(StatusCode.OUT_OF_RANGE, 'Envelope buffer too short for nonce and tag');
    }

    const nonce = envelope.subarray(ENVELOPE_HEADER_SIZE, nonceEnd);
    const aad = concatBytes(envelope.subarray(0, nonceEnd), userAad);
    try {
      return {
        plaintext: suite.open(key, nonce, aad, envelope.subarray(nonceEnd)),
        seq: header.seq,
        algorithm: header.type,
      };
    } catch (err: any) {
      throw new NalixStatus(StatusCode.UNAUTHENTICATED, `AEAD authentication failed: ${err?.message ?? err}`);
    }
  }
}

function requireKey(key: Uint8Array, use: string): void {
  if (key.length !== 32) {
    throw new NalixStatus(StatusCode.INVALID_ARGUMENT, `${use} key must be 32 bytes, got ${key.length}`);
  }
}
