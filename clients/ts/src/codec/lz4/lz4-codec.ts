import { NalixStatus, StatusCode } from '../../abstractions/nalix-status.js';

/**
 * Upper bound for OriginalLength on both encode and decode (LZ4CompressionConstants.MaxBlockSize). Hosts drop a
 * compressed frame above it, so larger payloads travel uncompressed.
 */
export const LZ4_MAX_ORIGINAL_LENGTH = 256 * 1024;

/**
 * The LZ4 block format cannot expand data by more than 255x. Headers claiming more than
 * this relative to the block size are rejected before any output buffer is allocated.
 */
export const LZ4_MAX_EXPANSION = 255;

// LZ4 block format end-of-block rules (spec): the last 5 bytes are literals, and the last
// match starts at least 12 bytes before the end. Encoders that break these produce blocks
// that the reference decoder rejects.
const LZ4_MIN_MATCH = 4;
const LZ4_LAST_LITERALS = 5;
const LZ4_MF_LIMIT = 12;

const LZ4_MAX_HASH_BITS = 16;
// Reused encoder state. Entries store position + 1, so zero means empty. A block uses and clears only the part of the
// table that suits its size: clearing all of it takes longer than compressing a small block.
const encoderHashTable = new Uint32Array(1 << LZ4_MAX_HASH_BITS);

// After 2^6 positions without a match the encoder looks at every second one only, after 2^6 more at every third, and so
// on, as the reference encoder does. Data that does not compress is passed over quickly.
const LZ4_SKIP_SHIFT = 6;

/** Runs up to this length are copied in a loop: creating the views for a bulk copy takes longer. */
const SHORT_COPY = 32;

function copyRun(dst: Uint8Array, to: number, src: Uint8Array, from: number, length: number): void {
  if (length > SHORT_COPY) {
    dst.set(src.subarray(from, from + length), to);
    return;
  }
  for (let i = 0; i < length; i++) {
    dst[to + i] = src[from + i];
  }
}

/** Copies a match, which may overlap its own output: what is there already is copied again, twice as much each time. */
function copyMatch(out: Uint8Array, op: number, offset: number, length: number): void {
  if (length <= SHORT_COPY) {
    for (let i = op; i < op + length; i++) {
      out[i] = out[i - offset];
    }
    return;
  }
  const from = op - offset;
  for (let done = 0; done < length; ) {
    const step = Math.min(offset + done, length - done);
    out.copyWithin(op + done, from, from + step);
    done += step;
  }
}

/** Writes an LZ4 length extension: a run of 255 bytes followed by the remainder. */
function writeLengthExtension(out: Uint8Array, op: number, len: number): number {
  let rest = len;
  while (rest >= 255) {
    out[op++] = 255;
    rest -= 255;
  }
  out[op++] = rest;
  return op;
}

/**
 * Encodes `src` as a raw LZ4 block (LZ4 block format, no frame magic, no checksums).
 *
 * Greedy hash-table encoder that searches less where nothing repeats. It always returns a valid block, possibly
 * literal-only for incompressible input, and it honours the end-of-block rules that the reference decoder enforces.
 */
export function lz4EncodeBlock(src: Uint8Array): Uint8Array {
  const n = src.length;
  const words = new DataView(src.buffer, src.byteOffset, n);
  const out = new Uint8Array(n + Math.floor(n / 255) + 16); // LZ4_compressBound
  const matchLimit = n - LZ4_LAST_LITERALS; // a match must end at or before this index
  const lastMatchStart = n - LZ4_MF_LIMIT; // a match must start at or before this index
  let op = 0;
  let anchor = 0; // first byte not yet emitted as part of a sequence
  let ip = 0;
  let misses = 1 << LZ4_SKIP_SHIFT;

  const hashBits = Math.min(LZ4_MAX_HASH_BITS, 33 - Math.clz32(n));
  const hashShift = 32 - hashBits;
  encoderHashTable.fill(0, 0, 1 << hashBits);
  while (ip <= lastMatchStart) {
    const seq = words.getUint32(ip, true);
    const slot = Math.imul(seq, 2654435761) >>> hashShift;
    const ref = encoderHashTable[slot] - 1;
    encoderHashTable[slot] = ip + 1;

    if (ref < 0 || ip - ref > 0xffff || words.getUint32(ref, true) !== seq) {
      ip += misses++ >> LZ4_SKIP_SHIFT;
      continue;
    }

    let matchLen = LZ4_MIN_MATCH;
    while (ip + matchLen < matchLimit && src[ref + matchLen] === src[ip + matchLen]) {
      matchLen++;
    }

    // Sequence: token | literal-length ext | literals | offset (LE u16) | match-length ext
    const litLen = ip - anchor;
    const matchCode = matchLen - LZ4_MIN_MATCH;
    out[op++] = ((litLen >= 15 ? 15 : litLen) << 4) | (matchCode >= 15 ? 15 : matchCode);
    if (litLen >= 15) op = writeLengthExtension(out, op, litLen - 15);
    copyRun(out, op, src, anchor, litLen);
    op += litLen;
    const offset = ip - ref;
    out[op++] = offset & 0xff;
    out[op++] = offset >>> 8;
    if (matchCode >= 15) op = writeLengthExtension(out, op, matchCode - 15);

    ip += matchLen;
    anchor = ip;
    misses = 1 << LZ4_SKIP_SHIFT;
  }

  // Final sequence: literals only, covering everything after the last match.
  const lastLits = n - anchor;
  out[op++] = (lastLits >= 15 ? 15 : lastLits) << 4;
  if (lastLits >= 15) op = writeLengthExtension(out, op, lastLits - 15);
  out.set(src.subarray(anchor), op);
  op += lastLits;

  return out.slice(0, op);
}

/**
 * Decodes a raw LZ4 block into exactly `outLength` bytes.
 *
 * Every read and write is bounds-checked, and any malformed input throws DATA_LOSS.
 * This is intentionally not lz4js.decompressBlock: that routine does no bounds checks,
 * so a corrupt match offset decodes to zeros and writes past the end are dropped
 * silently, which can still produce a buffer of the right length.
 */
export function lz4DecodeBlock(src: Uint8Array, outLength: number): Uint8Array {
  const out = new Uint8Array(outLength);
  const end = src.length;
  let ip = 0;
  let op = 0;

  const fail = (why: string): never => {
    throw new NalixStatus(StatusCode.DATA_LOSS, `LZ4 block corrupt: ${why}`);
  };
  // Reads the 255-continuation length extension that follows a saturated nibble.
  const readExtended = (base: number): number => {
    let len = base;
    let b: number;
    do {
      if (ip >= end) fail('truncated length extension');
      b = src[ip++];
      len += b;
    } while (b === 255);
    return len;
  };

  for (;;) {
    if (ip >= end) fail('truncated sequence token');
    const token = src[ip++];

    let literals = token >>> 4;
    if (literals === 15) literals = readExtended(15);
    if (literals > 0) {
      if (literals > end - ip) fail('literal run exceeds input');
      if (literals > outLength - op) fail('output exceeds OriginalLength');
      copyRun(out, op, src, ip, literals);
      ip += literals;
      op += literals;
    }

    // The final sequence of a block carries literals only and ends the input.
    if (ip === end) break;

    if (end - ip < 2) fail('truncated match offset');
    const offset = src[ip] | (src[ip + 1] << 8);
    ip += 2;
    if (offset === 0 || offset > op) fail('match offset outside decoded window');

    let matchLen = token & 0x0f;
    if (matchLen === 15) matchLen = readExtended(15);
    matchLen += 4; // MINMATCH
    if (matchLen > outLength - op) fail('output exceeds OriginalLength');

    copyMatch(out, op, offset, matchLen);
    op += matchLen;
  }

  if (op !== outLength) {
    fail(`decoded ${op} bytes, OriginalLength is ${outLength}`);
  }
  return out;
}
