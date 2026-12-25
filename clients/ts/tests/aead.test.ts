/** The ciphers: the one of Node.js, the portable one that browsers use, and what both have to refuse. */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { salsa20 } from '@noble/ciphers/salsa.js';
import { chacha20poly1305 } from '@noble/ciphers/chacha.js';
import { portableChacha20Poly1305 } from '../src/codec/security/aead/aead-suite.js';
import { nodeChacha20Poly1305 } from '../src/codec/security/aead/node-chacha20-poly1305.js';
import { streamCipherPoly1305 } from '../src/codec/security/aead/stream-cipher-poly1305.js';
import { CipherSuiteType, FrameCipher, FramePipeline, NalixStatus, Packet, StatusCode } from '../src/index.js';

const random = (size: number) => crypto.getRandomValues(new Uint8Array(size));
const unaligned = (bytes: Uint8Array) => {
  const shifted = new Uint8Array(bytes.length + 1);
  shifted.set(bytes, 1);
  return shifted.subarray(1);
};
const SIZES = [0, 1, 15, 16, 17, 63, 64, 65, 1000, 60_001];

test('aead: Node.js brings the cipher, and it agrees with the portable one', () => {
  const node = nodeChacha20Poly1305(portableChacha20Poly1305);
  assert.ok(node);
  for (const size of SIZES) {
    for (const aadSize of [0, 6, 16, 30]) {
      const [key, nonce, aad, text] = [random(32), random(12), random(aadSize), random(size)];
      const expected = chacha20poly1305(key, nonce, aad).encrypt(text);
      for (const aead of [node, portableChacha20Poly1305]) {
        assert.deepEqual(aead.seal(key, nonce, aad, unaligned(text)), expected);
        const opened = aead.open(key, nonce, aad, unaligned(expected));
        assert.deepEqual(opened, text);
        assert.equal(Object.getPrototypeOf(opened), Uint8Array.prototype); // slice() of a Buffer would not copy
        assert.equal(opened.buffer.byteLength, size);
      }
    }
  }
});

test('aead: every cipher refuses what was changed, wherever it was', () => {
  const nonces = [12, 12, 8];
  [nodeChacha20Poly1305(portableChacha20Poly1305)!, portableChacha20Poly1305, streamCipherPoly1305(salsa20)].forEach((aead, i) => {
    const [key, nonce, aad, text] = [random(32), random(nonces[i]!), random(30), random(100)];
    const sealed = aead.seal(key, nonce, aad, text);
    assert.deepEqual(aead.open(key, nonce, aad, sealed), text);
    for (const part of [key, nonce, aad, sealed]) {
      for (const at of [0, part.length >> 1, part.length - 1]) {
        part[at]! ^= 1;
        assert.throws(() => aead.open(key, nonce, aad, sealed), /invalid tag/);
        part[at]! ^= 1;
      }
    }
    assert.throws(() => aead.open(key, nonce, aad, new Uint8Array(16)), /invalid tag/);
  });
});

test('aead: a runtime without the cipher, or with a wrong one, falls back', () => {
  const { getBuiltinModule } = process;
  const real = getBuiltinModule('node:crypto') as any;
  const using = (replacement: unknown) => {
    (process as any).getBuiltinModule = replacement;
    return nodeChacha20Poly1305(portableChacha20Poly1305);
  };
  try {
    assert.equal(using(undefined), null);
    assert.equal(using(() => undefined), null);
    assert.equal(using(() => ({})), null);
    assert.equal(using(() => ({ createCipheriv: () => { throw new Error('Unknown cipher'); } })), null);
    const ignored = { setAAD() {}, setAuthTag() {} };
    const wrong = { ...ignored, final() {}, getAuthTag: () => new Uint8Array(16), update: (b: Uint8Array) => b.slice() };
    assert.equal(using(() => ({ createCipheriv: () => wrong, createDecipheriv: () => wrong })), null);
    // Right in all but the comparison of the tag
    const trusting = (...args: unknown[]) => {
      const decipher = real.createDecipheriv(...args);
      return { ...ignored, update: (b: Uint8Array) => decipher.update(b), final: () => new Uint8Array(0) };
    };
    assert.equal(using(() => ({ createCipheriv: real.createCipheriv, createDecipheriv: trusting })), null);
    assert.ok(using(() => real));
  } finally {
    process.getBuiltinModule = getBuiltinModule;
  }
});

test('pipeline: the bytes on the wire are those of the processed packet', () => {
  const secret = random(32);
  for (const algorithm of [CipherSuiteType.Chacha20Poly1305, CipherSuiteType.Salsa20Poly1305]) {
    for (const encryptionEnabled of [true, false]) {
      const state = { secret, encryptionEnabled, algorithm };
      const config = { compressionEnabled: true, compressionThreshold: 512, algorithm };
      const packet = Packet.create(0x0200, new Uint8Array(3000).fill(5), { priority: 2 });
      const wire = FramePipeline.encodeOutbound(packet, config, state, () => 9, () => 77);
      const { packet: opened, seq } = FramePipeline.processInboundWithSeq(Packet.decode(wire), state);
      assert.deepEqual([opened.opcode, opened.priority, opened.sequenceId, opened.flags], [0x0200, 2, 9, 0]);
      assert.deepEqual([opened.payload, seq], [packet.payload, encryptionEnabled ? 77 : undefined]);
      assert.deepEqual([packet.sequenceId, packet.flags], [0, 0]);
    }
  }
  assert.throws(
    () => FrameCipher.encryptFrame(new Uint8Array(6), new Uint8Array(1), new Uint8Array(31), 1),
    (e) => e instanceof NalixStatus && e.code === StatusCode.INVALID_ARGUMENT
  );
});
