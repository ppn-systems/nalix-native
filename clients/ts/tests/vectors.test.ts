/** Compares compression, encryption and key derivation with what Nalix itself wrote to `tests/vectors`. */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { x25519 } from '@noble/curves/ed25519.js';
import { getAeadSuite, portableChacha20Poly1305 } from '../src/codec/security/aead/aead-suite.js';
import { HandshakeX25519 } from '../src/codec/security/handshake-x25519.js';
import { solvePowChallenge } from '../src/codec/security/proof-of-work-solver.js';
import { computeResumeProof, computeResumeResponseProof } from '../src/codec/security/session-resume-proof.js';
import { FrameCipher } from '../src/codec/transforms/frame-cipher.js';
import { FrameCompression } from '../src/codec/transforms/frame-compression.js';
import { CipherSuiteType, NalixStatus } from '../src/index.js';

const HEADER = 6;
const ENVELOPE_HEADER = 12;

/** The lines of a file, split into the kind of the line and its fields. */
function vectors(file: string): string[][] {
  const text = readFileSync(new URL(`../../../../tests/vectors/${file}`, import.meta.url), 'utf8');
  return text.trim().split(/\r?\n/).map((line) => line.split(' '));
}

const hex = (text: string): Uint8Array => (text === '-' ? new Uint8Array(0) : new Uint8Array(Buffer.from(text, 'hex')));

const same = (a: Uint8Array, b: Uint8Array): boolean => Buffer.compare(a, b) === 0;

/** Pieces such as `00FF*3` with `+` between them. */
function payload(text: string): Uint8Array {
  const pieces = text.split('+').map((piece) => {
    const [unit, count] = piece.split('*') as [string, string];
    return Buffer.from(unit.repeat(Number(count)), 'hex');
  });
  return new Uint8Array(Buffer.concat(pieces));
}

/** The result, or null when the input is refused the way it should be. */
function attempt(action: () => Uint8Array): Uint8Array | null {
  try {
    return action();
  } catch (error) {
    assert.ok(error instanceof NalixStatus, String(error));
    return null;
  }
}

function expectResult(actual: Uint8Array | null, expected: string, input: string): void {
  assert.equal(actual ? Buffer.from(actual).toString('hex').toUpperCase() || '-' : 'refused', expected, input);
}

test('vectors: LZ4 frames mean the same as in Nalix', () => {
  const lines = vectors('lz4.txt');
  assert.ok(lines.length > 1600);
  for (const [kind, first, second] of lines as [string, string, string][]) {
    if (kind === 'good') {
      const expected = payload(first);
      assert.ok(same(FrameCompression.decompress(hex(second)), expected), first);
      const own = FrameCompression.compress(expected);
      if (own) assert.ok(same(FrameCompression.decompress(own), expected), first);
    } else {
      expectResult(attempt(() => FrameCompression.decompress(hex(first))), second, first);
    }
  }
});

test('vectors: encrypted frames are those of Nalix', () => {
  const lines = vectors('cipher.txt');
  assert.ok(lines.length > 250);
  let portable = 0;
  for (const line of lines) {
    if (line[0] === 'good') {
      const [key, plain, frame] = [hex(line[1]!), hex(line[4]!), hex(line[5]!)];
      const opened = FrameCipher.decrypt(frame.subarray(HEADER), key, frame.subarray(0, HEADER));
      assert.ok(same(opened.plaintext, plain.subarray(HEADER)));
      assert.equal(opened.seq, Number(line[3]));

      // With the same nonce, encrypting gives the same bytes.
      const suite = getAeadSuite(Number(line[2]));
      const start = HEADER + ENVELOPE_HEADER;
      const end = start + suite.nonceSize;
      const aad = Buffer.concat([frame.subarray(HEADER, end), frame.subarray(0, HEADER)]);
      const nonce = frame.subarray(start, end);
      assert.ok(same(suite.seal(key, nonce, aad, plain.subarray(HEADER)), frame.subarray(end)));

      // Browsers use the portable cipher, which Node.js replaces with its own.
      if (suite.type === CipherSuiteType.Chacha20Poly1305) {
        portable++;
        assert.ok(same(portableChacha20Poly1305.seal(key, nonce, aad, plain.subarray(HEADER)), frame.subarray(end)));
        assert.ok(same(portableChacha20Poly1305.open(key, nonce, aad, frame.subarray(end)), plain.subarray(HEADER)));
      }
    } else {
      const [key, frame] = [hex(line[1]!), hex(line[2]!)];
      expectResult(attempt(() => FrameCipher.decrypt(frame.subarray(HEADER), key, frame.subarray(0, HEADER)).plaintext), line[3]!, line[2]!);
    }
  }
  assert.ok(portable > 10);
});

test('vectors: keys and proofs are those of Nalix', async () => {
  const derive: Record<string, (...input: [Uint8Array, Uint8Array, Uint8Array, Uint8Array]) => Uint8Array> = {
    master: (a, b) => HandshakeX25519.computeMasterSecret(a, b),
    'server-proof': (a, b) => HandshakeX25519.computeServerProof(a, b),
    'client-proof': (a, b) => HandshakeX25519.computeClientProof(a, b),
    'server-finish': (a, b) => HandshakeX25519.computeServerFinishProof(a, b),
    rekey: (a) => HandshakeX25519.deriveRekeySecret(a),
    transcript: (a, b, c, d) => HandshakeX25519.computeTranscriptHash(a, b, c, d),
    session: (a, b, c, d) => HandshakeX25519.deriveSessionKey(a, b, c, d),
    agreement: (a, b) => x25519.getSharedSecret(a, b),
  };
  const lines = vectors('keys.txt');
  assert.ok(lines.length === 110);
  for (const [kind, ...fields] of lines as [string, ...string[]][]) {
    if (kind === 'work') {
      const challenge = { nonce: hex(fields[0]!), difficulty: Number(fields[1]), timestampTicks: BigInt(fields[2]!) };
      assert.equal(await solvePowChallenge(challenge), Number(fields[3]));
    } else if (kind.startsWith('resume-')) {
      const proof = kind === 'resume-request' ? computeResumeProof : computeResumeResponseProof;
      expectResult(proof(hex(fields[0]!), BigInt(fields[1]!), BigInt(fields[2]!)), fields[3]!, kind);
    } else {
      const input = fields.slice(0, -1).map(hex) as [Uint8Array, Uint8Array, Uint8Array, Uint8Array];
      expectResult(derive[kind]!(...input), fields.at(-1)!, kind);
    }
  }
});
