import type { Aead } from './aead-suite.js';
import { constantTimeEquals } from '../bytes.js';
import { POLY1305_TAG_SIZE } from './stream-cipher-poly1305.js';

/** The part of `node:crypto` used here, declared so that the package needs no types of Node.js. */
interface NodeCrypto {
  createCipheriv(name: string, key: Uint8Array, nonce: Uint8Array, options: typeof OPTIONS): NodeCipher;
  createDecipheriv(name: string, key: Uint8Array, nonce: Uint8Array, options: typeof OPTIONS): NodeCipher;
}

interface NodeCipher {
  setAAD(aad: Uint8Array): void;
  setAuthTag(tag: Uint8Array): void;
  getAuthTag(): Uint8Array;
  update(data: Uint8Array): Uint8Array;
  final(): Uint8Array;
}

const NAME = 'chacha20-poly1305';
const OPTIONS = { authTagLength: POLY1305_TAG_SIZE } as const;

function aeadOf(crypto: NodeCrypto): Aead {
  return {
    seal(key, nonce, aad, plaintext, out = new Uint8Array(plaintext.length + POLY1305_TAG_SIZE)) {
      const cipher = crypto.createCipheriv(NAME, key, nonce, OPTIONS);
      cipher.setAAD(aad);
      out.set(cipher.update(plaintext));
      cipher.final();
      out.set(cipher.getAuthTag(), plaintext.length);
      return out;
    },
    open(key, nonce, aad, data) {
      const decipher = crypto.createDecipheriv(NAME, key, nonce, OPTIONS);
      decipher.setAAD(aad);
      decipher.setAuthTag(data.subarray(data.length - POLY1305_TAG_SIZE));
      const plaintext = decipher.update(data.subarray(0, data.length - POLY1305_TAG_SIZE));
      try {
        decipher.final(); // compares the tag
      } catch {
        plaintext.fill(0);
        throw new Error('invalid tag');
      }
      // A plain view: slice() of the Buffer of Node.js does not copy as that of every other payload does.
      return new Uint8Array(plaintext.buffer as ArrayBuffer, plaintext.byteOffset, plaintext.length);
    },
  };
}

/** Whether `aead` gives the messages of `reference`, opens them, and refuses one that was changed. */
function agrees(aead: Aead, reference: Aead): boolean {
  const [key, nonce, text] = [new Uint8Array(32).fill(1), new Uint8Array(12).fill(2), new Uint8Array(65).fill(3)];
  const sealed = reference.seal(key, nonce, text, text);
  if (
    !constantTimeEquals(aead.seal(key, nonce, text, text), sealed) ||
    !constantTimeEquals(aead.open(key, nonce, text, sealed), text)
  ) {
    return false;
  }
  sealed[0] ^= 1;
  try {
    aead.open(key, nonce, text, sealed);
    return false; // an imitation of Node.js that does not look at the tag
  } catch {
    return true;
  }
}

/**
 * ChaCha20-Poly1305 of OpenSSL, or null where the runtime has none or one that disagrees with `reference`. The module
 * is asked for at run time, so bundlers for browsers never see it.
 */
export function nodeChacha20Poly1305(reference: Aead): Aead | null {
  try {
    const { process } = globalThis as { process?: { getBuiltinModule?(name: string): unknown } };
    const crypto = process?.getBuiltinModule?.('node:crypto') as NodeCrypto | undefined;
    if (!crypto) {
      return null;
    }
    const aead = aeadOf(crypto);
    return agrees(aead, reference) ? aead : null;
  } catch {
    return null;
  }
}
