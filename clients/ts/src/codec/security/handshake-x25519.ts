import { keccak_256 } from '@noble/hashes/sha3.js';
import { hmac } from '@noble/hashes/hmac.js';
import { concatBytes } from './bytes.js';

const label = (text: string): Uint8Array => new TextEncoder().encode(text);

const SESSION_LABEL = label('nalix-handshake/session');
const SERVER_PROOF_LABEL = label('nalix-handshake/server-proof');
const CLIENT_PROOF_LABEL = label('nalix-handshake/client-proof');
const SERVER_FINISH_LABEL = label('nalix-handshake/server-finish');
const REKEY_LABEL = label('nalix-session/rekey');

/**
 * Handshake key schedule: HKDF using HMAC-Keccak256, as specified in Nalix.Codec.Security.HandshakeX25519.
 */
export class HandshakeX25519 {
  /** HKDF-Extract: PRK = HMAC-Hash(salt, IKM) */
  public static hkdfExtract(salt: Uint8Array | null, ikm: Uint8Array): Uint8Array {
    const actualSalt = salt && salt.length > 0 ? salt : new Uint8Array(32);
    return hmac(keccak_256, actualSalt, ikm);
  }

  /** HKDF-Expand, first block only: OKM = HMAC-Hash(PRK, info || 0x01) */
  public static hkdfExpand(prk: Uint8Array, info: Uint8Array): Uint8Array {
    return hmac(keccak_256, prk, concatBytes(info, Uint8Array.of(1)));
  }

  /** Combines the ephemeral-ephemeral and static-ephemeral shared secrets into the master secret. */
  public static computeMasterSecret(sharedSecretEE: Uint8Array, sharedSecretSE: Uint8Array): Uint8Array {
    const ikm = concatBytes(sharedSecretEE, sharedSecretSE);
    try {
      return this.hkdfExtract(null, ikm);
    } finally {
      ikm.fill(0);
    }
  }

  /**
   * Keccak256 of the 144-byte handshake transcript: 4 segments of [4 bytes LE length | 32 bytes data].
   */
  public static computeTranscriptHash(
    clientPublicKey: Uint8Array,
    clientNonce: Uint8Array,
    serverPublicKey: Uint8Array,
    serverNonce: Uint8Array
  ): Uint8Array {
    const segment = (value: Uint8Array): Uint8Array[] => {
      const length = new Uint8Array(4);
      new DataView(length.buffer).setInt32(0, value.length, true);
      return [length, value];
    };
    return keccak_256(
      concatBytes(
        ...segment(clientPublicKey),
        ...segment(clientNonce),
        ...segment(serverPublicKey),
        ...segment(serverNonce)
      )
    );
  }

  public static computeServerProof(masterSecret: Uint8Array, transcriptHash: Uint8Array): Uint8Array {
    return this.hkdfExpand(masterSecret, concatBytes(SERVER_PROOF_LABEL, transcriptHash));
  }

  public static computeClientProof(masterSecret: Uint8Array, transcriptHash: Uint8Array): Uint8Array {
    return this.hkdfExpand(masterSecret, concatBytes(CLIENT_PROOF_LABEL, transcriptHash));
  }

  public static computeServerFinishProof(masterSecret: Uint8Array, transcriptHash: Uint8Array): Uint8Array {
    return this.hkdfExpand(masterSecret, concatBytes(SERVER_FINISH_LABEL, transcriptHash));
  }

  public static deriveSessionKey(
    masterSecret: Uint8Array,
    clientNonce: Uint8Array,
    serverNonce: Uint8Array,
    transcriptHash: Uint8Array
  ): Uint8Array {
    return this.hkdfExpand(masterSecret, concatBytes(SESSION_LABEL, clientNonce, serverNonce, transcriptHash));
  }

  /**
   * Derives a new session key during mid-session key rotation (Rekey).
   * Matches Nalix.Codec.Security.HandshakeX25519.DeriveRekeySecret.
   */
  public static deriveRekeySecret(currentSecret: Uint8Array): Uint8Array {
    return this.hkdfExpand(currentSecret, REKEY_LABEL);
  }
}
