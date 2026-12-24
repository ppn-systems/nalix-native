/** The proof-of-work search: its results, and that it leaves room for everything else. */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { keccak_256 } from '@noble/hashes/sha3.js';
import { hasLeadingZeroBits, solvePowChallenge } from '../src/index.js';

const challengeOf = (seed: number, difficulty: number) => ({
  nonce: new Uint8Array(32).fill(seed),
  difficulty,
  timestampTicks: 0x0102030405060708n + BigInt(seed),
});

test('pow: it finds the smallest solution, by the Keccak-256 of the puzzle', async () => {
  for (let seed = 1; seed < 6; seed++) {
    const challenge = challengeOf(seed, 9);
    const puzzle = new Uint8Array(49);
    const view = new DataView(puzzle.buffer);
    puzzle.set(challenge.nonce);
    puzzle[32] = 9;
    view.setBigInt64(33, challenge.timestampTicks, true);
    let expected = 0;
    for (; !hasLeadingZeroBits(keccak_256(puzzle), 9); view.setBigInt64(41, BigInt(expected), true)) expected++;
    assert.equal(await solvePowChallenge(challenge), expected);
    for (const yieldEvery of [0, 1, 7, Number.POSITIVE_INFINITY]) {
      assert.equal(await solvePowChallenge(challenge, undefined, yieldEvery), expected);
    }
  }
});

/** Whether `attempt` succeeds one time in a few: a busy machine may hold up any single one. */
async function succeedsSometimes(attempt: () => Promise<boolean>): Promise<boolean> {
  for (let i = 0; i < 10; i++) {
    if (await attempt()) return true;
  }
  return false;
}

/** The longest time other work had to wait while `run` ran. */
async function longestWait(run: () => Promise<unknown>): Promise<number> {
  let last = performance.now();
  let longest = 0;
  const measure = () => {
    longest = Math.max(longest, performance.now() - last);
    last = performance.now();
  };
  const timer = setInterval(measure, 1);
  try {
    await run();
  } finally {
    clearInterval(timer);
  }
  measure();
  return longest;
}

const solveFor = (ms: number) => () =>
  assert.rejects(solvePowChallenge(challengeOf(1, 250), performance.now() + ms), /exceeded/);

test('pow: timers run every few milliseconds on Node.js', async () => {
  assert.ok(await succeedsSometimes(async () => (await longestWait(solveFor(200))) < 40));
});

test('pow: in a browser it depends neither on timers nor on setImmediate', async () => {
  const scope = globalThis as any;
  const { setImmediate, setTimeout, MessageChannel } = scope;
  let open = 0;
  let pauses = 0;
  scope.setImmediate = undefined;
  scope.setTimeout = () => assert.fail('a timer of a hidden page comes too late');
  scope.MessageChannel = class {
    channel = new MessageChannel();
    port1 = this.channel.port1;
    port2 = { postMessage: (m: unknown) => (pauses++, this.channel.port2.postMessage(m)), close: () => (open--, this.channel.port2.close()) };
    constructor() {
      open++;
    }
  };
  try {
    const pausesOften = async () => {
      pauses = 0;
      await solveFor(100)();
      return pauses >= 5;
    };
    assert.ok(await succeedsSometimes(pausesOften));
    assert.equal(open, 0); // a port left open keeps the process alive
    // Without both there is still the timer.
    scope.MessageChannel = undefined;
    scope.setTimeout = setTimeout;
    await solveFor(20)();
  } finally {
    Object.assign(scope, { setImmediate, setTimeout, MessageChannel });
  }
});
