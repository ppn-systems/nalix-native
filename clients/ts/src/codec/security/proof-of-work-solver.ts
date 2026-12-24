import { keccakP } from '@noble/hashes/sha3.js';
import { NalixStatus, StatusCode } from '../../abstractions/nalix-status.js';
import { ProofOfWorkChallenge } from '../protocol-frames/security/proof-of-work.js';

/** True when `hash` starts with at least `bits` zero bits. Matches ProofOfWorkSolver.HasLeadingZeroBits. */
export function hasLeadingZeroBits(hash: Uint8Array, bits: number): boolean {
  const whole = bits >>> 3;
  const rest = bits & 7;
  for (let i = 0; i < whole; i++) {
    if (hash[i] !== 0) return false;
  }
  if (rest > 0) {
    const mask = (0xff << (8 - rest)) & 0xff;
    if ((hash[whole] & mask) !== 0) return false;
  }
  return true;
}

/** Longest time the search holds the thread, so that a page keeps scrolling and animating (60 frames per second). */
const SLICE_MS = 8;
/** Hashes between two looks at the clock, well below a millisecond. */
const HASHES_PER_CHECK = 64;

/** Bytes Keccak-256 takes in at once. A puzzle of 49 bytes fits in one such block with its padding. */
const RATE = 136;
const PUZZLE_SIZE = 49;
const SOLUTION_OFFSET = 41;

/**
 * Keccak256 of one puzzle for many solutions. Working on one state directly saves the hasher that keccak_256()
 * creates for every call.
 */
class PuzzleHasher {
  private readonly _block = new DataView(new ArrayBuffer(RATE));
  private readonly _start = new Uint32Array(50);
  private readonly _state = new Uint32Array(50);
  private readonly _digest = new DataView(new ArrayBuffer(32));
  private readonly _digestBytes = new Uint8Array(this._digest.buffer);

  constructor(challenge: Pick<ProofOfWorkChallenge, 'nonce' | 'difficulty' | 'timestampTicks'>) {
    const bytes = new Uint8Array(this._block.buffer);
    bytes.set(challenge.nonce.subarray(0, 32), 0);
    bytes[32] = challenge.difficulty;
    this._block.setBigInt64(33, challenge.timestampTicks, true);
    bytes[PUZZLE_SIZE] = 0x01; // padding of the original Keccak, not of SHA-3
    bytes[RATE - 1] = 0x80;
    for (let i = 0; i < RATE / 4; i++) {
      this._start[i] = this._block.getUint32(i * 4, true);
    }
  }

  /** The hash for `solution`. The array is reused by the next call. */
  public hash(solution: number): Uint8Array {
    this._block.setUint32(SOLUTION_OFFSET, solution >>> 0, true);
    this._block.setUint32(SOLUTION_OFFSET + 4, Math.floor(solution / 0x1_0000_0000), true);
    for (let i = SOLUTION_OFFSET >> 2; i * 4 < PUZZLE_SIZE; i++) {
      this._start[i] = this._block.getUint32(i * 4, true);
    }
    this._state.set(this._start);
    keccakP(this._state);
    for (let i = 0; i < 8; i++) {
      this._digest.setUint32(i * 4, this._state[i], true);
    }
    return this._digestBytes;
  }
}

/**
 * Lets the event loop run other tasks. In browsers through a message rather than a timer, because they hold the timers
 * of a hidden page back to one per second or less. On Node.js through setImmediate: there a port hands over up to a
 * thousand messages before anything else runs.
 */
class Breather {
  private readonly _immediate = (globalThis as { setImmediate?: (callback: () => void) => unknown }).setImmediate;
  private readonly _channel =
    this._immediate || typeof MessageChannel !== 'function' ? null : new MessageChannel();

  public pause(): Promise<void> {
    return new Promise((resolve) => {
      if (this._channel) {
        this._channel.port1.onmessage = () => resolve();
        this._channel.port2.postMessage(null);
      } else if (this._immediate) {
        this._immediate.call(globalThis, resolve);
      } else {
        setTimeout(resolve, 0);
      }
    });
  }

  public close(): void {
    this._channel?.port1.close();
    this._channel?.port2.close();
  }
}

/**
 * Solves a Nalix proof-of-work puzzle: the smallest non-negative `solution` such that
 * Keccak256(Nonce[32] || Difficulty[1] || TimestampTicks[8 LE] || Solution[8 LE]) has `difficulty`
 * leading zero bits. Port of Nalix.Codec.Security.ProofOfWorkSolver.
 *
 * The search runs in slices of a few milliseconds, and of at most `yieldEvery` attempts, between which other tasks
 * run: input, rendering, heartbeats, request timeouts. It goes on at full speed in a hidden tab. It stops with
 * DEADLINE_EXCEEDED once `deadline` (performance.now() ms) passes, so the handshake timeout also bounds the solve (as
 * in ppn-systems/nalix#469), and with CANCELLED when `signal` is aborted.
 */
export async function solvePowChallenge(
  challenge: Pick<ProofOfWorkChallenge, 'nonce' | 'difficulty' | 'timestampTicks'>,
  deadline: number = Number.POSITIVE_INFINITY,
  yieldEvery: number = 16384,
  signal?: AbortSignal
): Promise<number> {
  const { difficulty } = challenge;
  if (difficulty === 0) {
    return 0;
  }
  if (difficulty > 256) {
    throw new NalixStatus(StatusCode.INVALID_ARGUMENT, `Proof-of-work difficulty ${difficulty} is out of range`);
  }

  const hasher = new PuzzleHasher(challenge);
  const breather = new Breather();
  try {
    for (let next = 0; next < Number.MAX_SAFE_INTEGER; ) {
      const now = performance.now();
      if (signal?.aborted) {
        throw new NalixStatus(StatusCode.CANCELLED, 'The proof-of-work solve was aborted');
      }
      if (now > deadline) {
        throw new NalixStatus(StatusCode.DEADLINE_EXCEEDED, 'Proof-of-work solve exceeded the handshake timeout');
      }

      const sliceEnd = Math.min(now + SLICE_MS, deadline);
      const last = Math.min(next + Math.max(1, yieldEvery), Number.MAX_SAFE_INTEGER);
      do {
        const stop = Math.min(next + HASHES_PER_CHECK, last);
        for (; next < stop; next++) {
          if (hasLeadingZeroBits(hasher.hash(next), difficulty)) {
            return next;
          }
        }
      } while (next < last && performance.now() < sliceEnd);
      await breather.pause();
    }
  } finally {
    breather.close();
  }
  throw new NalixStatus(StatusCode.RESOURCE_EXHAUSTED, 'Proof-of-work search space exhausted');
}
