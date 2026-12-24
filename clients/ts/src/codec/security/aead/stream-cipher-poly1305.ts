import { poly1305 } from '@noble/ciphers/_poly1305.js';
import { constantTimeEquals } from '../bytes.js';
import type { Aead } from './aead-suite.js';

export const POLY1305_TAG_SIZE = 16;

/** Both ciphers work in blocks of this size. */
const BLOCK_SIZE = 64;
const ZEROS = new Uint8Array(16);

/** XORs `data` with the key stream from block 0 on and writes the result to `output`. */
type StreamCipher = (key: Uint8Array, nonce: Uint8Array, data: Uint8Array, output: Uint8Array) => Uint8Array;

/** The tag of RFC 8439: AAD || pad16 || ciphertext || pad16 || len(AAD) u64 LE || len(ciphertext) u64 LE. */
function computeTag(polyKey: Uint8Array, aad: Uint8Array, ciphertext: Uint8Array): Uint8Array {
  const lengths = new Uint8Array(16);
  const view = new DataView(lengths.buffer);
  view.setUint32(0, aad.length, true);
  view.setUint32(8, ciphertext.length, true); // below 4 GiB, as every buffer here
  return poly1305
    .create(polyKey)
    .update(aad)
    .update(ZEROS.subarray(0, -aad.length & 15))
    .update(ciphertext)
    .update(ZEROS.subarray(0, -ciphertext.length & 15))
    .update(lengths)
    .digest();
}

/**
 * The construction of RFC 8439 over a stream cipher: block 0 of the key stream gives the one-time key of the tag, the
 * text is encrypted from block 1 on. Both are made in one run of the cipher, over a block of zeros and the text behind
 * it, which halves the time of a short message.
 */
export function streamCipherPoly1305(cipher: StreamCipher): Aead {
  /** Encrypts or decrypts `text` and hands over the key of the tag, which is gone afterwards. */
  const run = <T>(
    key: Uint8Array,
    nonce: Uint8Array,
    text: Uint8Array,
    use: (polyKey: Uint8Array, result: Uint8Array) => T
  ): T => {
    const blocks = new Uint8Array(BLOCK_SIZE + text.length);
    blocks.set(text, BLOCK_SIZE);
    cipher(key, nonce, blocks, blocks);
    try {
      return use(blocks.subarray(0, 32), blocks.subarray(BLOCK_SIZE));
    } finally {
      blocks.fill(0); // the key of the tag, and the plaintext of a message that was refused
    }
  };

  return {
    seal: (key, nonce, aad, plaintext, out = new Uint8Array(plaintext.length + POLY1305_TAG_SIZE)) =>
      run(key, nonce, plaintext, (polyKey, ciphertext) => {
        out.set(ciphertext);
        out.set(computeTag(polyKey, aad, ciphertext), ciphertext.length);
        return out;
      }),
    open(key, nonce, aad, data) {
      const ciphertext = data.subarray(0, data.length - POLY1305_TAG_SIZE);
      const tag = data.subarray(data.length - POLY1305_TAG_SIZE);
      return run(key, nonce, ciphertext, (polyKey, plaintext) => {
        if (!constantTimeEquals(computeTag(polyKey, aad, ciphertext), tag)) {
          throw new Error('invalid tag');
        }
        return plaintext.slice();
      });
    },
  };
}
