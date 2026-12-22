/**
 * Behaviour ported from Nalix 14.4.2 .. 14.4.5 (see CHANGELOG 0.3.0).
 */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { chacha20poly1305 } from '@noble/ciphers/chacha.js';
import { x25519 } from '@noble/curves/ed25519.js';
import {
  CipherSuiteType,
  ConnectivityState,
  ControlType,
  FrameCipher,
  NalixStatus,
  Packet,
  ProtocolAdvice,
  ProtocolOpCode,
  ProtocolReason,
  ReconnectSupervisor,
  SessionResumeStage,
  StatusCode,
  WebSocketSession,
  computeResumeProof,
  computeResumeResponseProof,
  encodeDirective,
  encodeResumePayload,
  verifyResumeResponseProof,
} from '../src/index.js';
import { FakeWs, HostedSession, WireSession, controlPayload, plainFrame, serverFrame, tick, withFakeWs } from './support.js';

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const until = async (condition: () => boolean) => {
  for (let i = 0; i < 400 && !condition(); i++) await sleep(5);
  assert.ok(condition(), 'condition was not met in time');
};
const code = (expected: StatusCode) => (e: any) => {
  assert.ok(e instanceof NalixStatus, String(e));
  assert.equal(e.code, expected, e.message);
  return true;
};

function failDirective(sequenceId: number, opcode: number, options: { advice?: ProtocolAdvice; retryAfterMs?: number; credit?: number } = {}) {
  return plainFrame(
    ProtocolOpCode.SYSTEM_DIRECTIVE,
    encodeDirective({
      type: ControlType.FAIL,
      reason: ProtocolReason.RATE_LIMITED,
      action: options.advice ?? ProtocolAdvice.RETRY,
      control: 0,
      arg0: opcode,
      arg1: options.retryAfterMs ?? 0,
      arg2: options.credit ?? 0,
    }),
    sequenceId
  );
}

// ---------------------------------------------------------------------------------------------
// Resume proof
// ---------------------------------------------------------------------------------------------

test('resume: the response proof is labelled, so a reflected request proof is refused', async () => {
  const key = new Uint8Array(32).fill(5);
  assert.equal(verifyResumeResponseProof(key, 9n, computeResumeResponseProof(key, 9n)), true);
  assert.equal(verifyResumeResponseProof(key, 9n, computeResumeProof(key, 9n)), false);

  const s = new WireSession();
  s.setSecret(key);
  s.sessionState.sessionToken = 9n;
  const resuming = s.resumeSession({ timeoutMs: 1000 });
  const request = s.lastSent();
  const reflected = request.payload.slice();
  reflected[0] = SessionResumeStage.RESPONSE;
  s.receive(plainFrame(ProtocolOpCode.SESSION_SIGNAL, reflected, request.header.sequenceId));
  await assert.rejects(resuming, code(StatusCode.UNAUTHENTICATED));
});

test('resume: the host encrypts its response under the restored key', async () => {
  const key = new Uint8Array(32).fill(6);
  const s = new WireSession();
  s.setSecret(key);
  s.sessionState.sessionToken = 9n;
  const resuming = s.resumeSession({ timeoutMs: 1000 });
  const payload = encodeResumePayload(SessionResumeStage.RESPONSE, 10n, ProtocolReason.NONE, computeResumeResponseProof(key, 10n));
  s.receive(serverFrame(ProtocolOpCode.SESSION_SIGNAL, payload, key, 1, s.lastSent().header.sequenceId));
  assert.equal(await resuming, ProtocolReason.NONE);
  assert.equal(s.sessionState.sessionToken, 10n);
});

// ---------------------------------------------------------------------------------------------
// Rejections, retries
// ---------------------------------------------------------------------------------------------

test('directive: opcode 0 matches by sequence id; retry-after and credit are exposed', async () => {
  const s = new WireSession();
  const pending = s.request(0x0300, new Uint8Array([1]), { timeoutMs: 1000 });
  const { sequenceId } = s.lastSent().header;
  s.receive(failDirective(sequenceId, 0x0999)); // names another opcode: not this request's verdict
  s.receive(failDirective(sequenceId, 0, { retryAfterMs: 250, credit: 3 }));
  await assert.rejects(pending, (e: any) => {
    assert.equal(e.details.reason, ProtocolReason.RATE_LIMITED);
    assert.equal(e.details.retryAfterMs, 250);
    assert.equal(e.details.credit, 3);
    return true;
  });
});

test('request: retries timeouts with the same sequence id, then resolves', async () => {
  const s = new WireSession();
  const pending = s.request(0x0300, new Uint8Array([1]), { timeoutMs: 20, retryCount: 2 });
  await until(() => s.sent.length === 3);
  const ids = s.sent.map((b) => Packet.decode(b).header.sequenceId);
  assert.deepEqual(new Set(ids).size, 1);
  s.receive(plainFrame(0x0300, new Uint8Array([7]), ids[0]));
  assert.equal((await pending).payload[0], 7);
});

test('request: no retry by default, and a rejection is retried only when asked', async () => {
  const s = new WireSession();
  await assert.rejects(s.request(0x0300, null, { timeoutMs: 10 }), code(StatusCode.DEADLINE_EXCEEDED));
  assert.equal(s.sent.length, 1);

  const rejected = s.request(0x0300, null, { timeoutMs: 500, retryCount: 1 });
  s.receive(failDirective(s.lastSent().header.sequenceId, 0x0300));
  await assert.rejects(rejected);
  assert.equal(s.sent.length, 2);

  const started = performance.now();
  const retried = s.request(0x0300, null, { timeoutMs: 500, retryCount: 1, retryOnRejection: true });
  const { sequenceId } = s.lastSent().header;
  s.receive(failDirective(sequenceId, 0x0300, { retryAfterMs: 40 }));
  await until(() => s.sent.length === 4);
  assert.ok(performance.now() - started >= 38, 'the wait the server asked for is honoured');
  s.receive(plainFrame(0x0300, new Uint8Array([1]), sequenceId));
  await retried;

  const final = s.request(0x0300, null, { timeoutMs: 500, retryCount: 1, retryOnRejection: true });
  s.receive(failDirective(s.lastSent().header.sequenceId, 0x0300, { advice: ProtocolAdvice.DO_NOT_RETRY }));
  await assert.rejects(final);
  assert.equal(s.sent.length, 5);
});

test('request: the deadline bounds all attempts and reports the last failure', async () => {
  const s = new WireSession();
  const started = performance.now();
  await assert.rejects(
    s.request(0x0300, null, { timeoutMs: 30, retryCount: 100, deadlineMs: 80 }),
    code(StatusCode.DEADLINE_EXCEEDED)
  );
  assert.ok(performance.now() - started < 400);

  const rejected = s.request(0x0300, null, { retryCount: 5, retryOnRejection: true, deadlineMs: 100 });
  s.receive(failDirective(s.lastSent().header.sequenceId, 0x0300, { retryAfterMs: 5000 }));
  await assert.rejects(rejected, (e: any) => e.details?.reason === ProtocolReason.RATE_LIMITED);
  await assert.rejects(s.request(0x0300, null, { retryCount: -1 }), code(StatusCode.INVALID_ARGUMENT));
});

test('send: the same Packet object can be sent twice', () => {
  const key = new Uint8Array(32).fill(8);
  const s = new WireSession();
  s.setSecret(key);
  const packet = Packet.create(0x0300, new Uint8Array(2000).fill(1));
  const first = s.send(packet);
  const second = s.send(packet);
  assert.notEqual(first, second);
  assert.equal(packet.payload.length, 2000);
  assert.equal(packet.header.flags, 0);
  assert.equal(packet.header.sequenceId, 0);
});

test('time sync: an invalid server time is refused', async () => {
  const s = new WireSession();
  const syncing = s.syncTime(500);
  const payload = new Uint8Array(17);
  payload[0] = ControlType.TIMESYNCRESPONSE;
  s.receive(plainFrame(ProtocolOpCode.SYSTEM_TIMESYNC, payload, s.lastSent().header.sequenceId));
  await assert.rejects(syncing, code(StatusCode.DATA_LOSS));
});

// ---------------------------------------------------------------------------------------------
// Handshake
// ---------------------------------------------------------------------------------------------

test('handshake: a key trusted on first use is pinned for the session and handed to the callback', async () => {
  const stored: Uint8Array[] = [];
  const s = new HostedSession({
    onServerKeyTrusted: (key: Uint8Array) => {
      stored.push(key);
      throw new Error('disk full');
    },
  });
  await s.handshake({ timeoutMs: 2000 });
  assert.deepEqual(stored, [s.host.staticKey.publicKey]);

  s.host.received = [];
  await s.handshake({ timeoutMs: 2000 });
  assert.ok(!s.host.received.some((p) => p.header.opcode === ProtocolOpCode.SYSTEM_CONTROL), 'no second TOFU fetch');
  assert.equal(stored.length, 1);

  s.host.staticKey = x25519.keygen(); // another server answers: the pinned key must not verify
  await assert.rejects(s.handshake({ timeoutMs: 2000 }), code(StatusCode.UNAUTHENTICATED));
});

test('handshake: TOFU disabled without a key is refused before anything is sent', async () => {
  const s = new HostedSession({ allowTofu: false });
  await assert.rejects(s.handshake(), code(StatusCode.PERMISSION_DENIED));
  assert.equal(s.sent.length, 0);
});

test('handshake: an all-zero server ephemeral key is refused', async () => {
  const s = new HostedSession();
  s.host.ephemeral = { ...s.host.ephemeral, publicKey: new Uint8Array(32) };
  await assert.rejects(s.handshake({ timeoutMs: 2000 }), code(StatusCode.UNAUTHENTICATED));
});

// ---------------------------------------------------------------------------------------------
// Cipher suites
// ---------------------------------------------------------------------------------------------

test('cipher: Salsa20-Poly1305 envelopes round-trip and authenticate', () => {
  const key = crypto.getRandomValues(new Uint8Array(32));
  const aad = new Uint8Array([1, 2, 3]);
  for (const size of [0, 1, 63, 64, 65, 1000]) {
    const plain = crypto.getRandomValues(new Uint8Array(size));
    const envelope = FrameCipher.encrypt(plain, key, 5, CipherSuiteType.Salsa20Poly1305, aad);
    assert.equal(envelope.length, 12 + 8 + size + 16);
    const opened = FrameCipher.decrypt(envelope, key, aad);
    assert.deepEqual(opened, { plaintext: plain, seq: 5, algorithm: CipherSuiteType.Salsa20Poly1305 });
    for (const at of [8, 13, envelope.length - 1]) {
      const forged = envelope.slice();
      forged[at] ^= 1;
      assert.throws(() => FrameCipher.decrypt(forged, key, aad), code(StatusCode.UNAUTHENTICATED));
    }
  }
  assert.throws(() => FrameCipher.encrypt(new Uint8Array(1), key, 1, CipherSuiteType.Chacha20), code(StatusCode.UNIMPLEMENTED));
});

test('cipher: updateCipher switches right after the request and survives a lost ACK', async () => {
  const key = new Uint8Array(32).fill(0x41);
  const s = new WireSession();
  s.setSecret(key);
  const switching = s.updateCipher(CipherSuiteType.Salsa20Poly1305, 500);
  const request = s.lastSent();
  assert.equal(request.payload[5], CipherSuiteType.Chacha20Poly1305, 'the request itself uses the old suite');
  s.send(0x0300, new Uint8Array([1]));
  assert.equal(s.lastSent().payload[5], CipherSuiteType.Salsa20Poly1305);
  assert.deepEqual(s.sessionState.secret, key);
  s.receive(plainFrame(ProtocolOpCode.SYSTEM_CONTROL, controlPayload(ControlType.CIPHER_UPDATE_ACK), request.header.sequenceId));
  await switching;

  await assert.rejects(s.updateCipher(CipherSuiteType.Chacha20Poly1305, 20), code(StatusCode.DEADLINE_EXCEEDED));
  assert.equal(s.sessionState.algorithm, CipherSuiteType.Chacha20Poly1305);
  await assert.rejects(s.updateCipher(CipherSuiteType.Chacha20), code(StatusCode.UNIMPLEMENTED));
  await assert.rejects(new WireSession().updateCipher(CipherSuiteType.Salsa20Poly1305), code(StatusCode.FAILED_PRECONDITION));
});

test('cipher: the ChaCha20-Poly1305 envelope keeps its layout', () => {
  const key = new Uint8Array(32).fill(2);
  const envelope = FrameCipher.encrypt(new Uint8Array([9]), key, 3, undefined, new Uint8Array([7]));
  const aad = new Uint8Array(25);
  aad.set(envelope.subarray(0, 24));
  aad[24] = 7;
  assert.deepEqual(chacha20poly1305(key, envelope.subarray(12, 24), aad).decrypt(envelope.subarray(24)), new Uint8Array([9]));
});

// ---------------------------------------------------------------------------------------------
// Reconnect supervisor
// ---------------------------------------------------------------------------------------------

test('reconnect: backoff doubles, is capped and jittered', () => {
  const delays: number[] = [];
  const original = globalThis.setTimeout;
  let random = 0.5;
  try {
    (globalThis as any).setTimeout = (_: unknown, ms: number) => (delays.push(ms), 0);
    const supervisor = new ReconnectSupervisor(async () => {}, 0, 100, { maxDelayMs: 500, random: () => random });
    for (const r of [0.5, 0.5, 0.5, 0.5, 0, 1]) {
      random = r;
      (supervisor as any)._timer = null;
      supervisor.schedule();
    }
  } finally {
    globalThis.setTimeout = original;
  }
  assert.deepEqual(delays.map(Math.round), [100, 200, 400, 500, 400, 600]);
});

const reconnecting = { url: 'ws://fake.invalid/ws', autoReconnect: true, reconnectIntervalMs: 5, maxReconnectAttempts: 3 };

/** Answers the next resume request on `ws`. */
async function answerResume(ws: FakeWs, key: Uint8Array, reason = ProtocolReason.NONE): Promise<void> {
  await until(() => ws.sent.length > 0);
  const request = Packet.decode(ws.sent[0]);
  assert.equal(request.header.opcode, ProtocolOpCode.SESSION_SIGNAL);
  const payload = encodeResumePayload(SessionResumeStage.RESPONSE, 42n, reason, computeResumeResponseProof(key, 42n));
  ws.deliver(plainFrame(ProtocolOpCode.SESSION_SIGNAL, payload, request.header.sequenceId));
}

test(
  'reconnect: requests wait for the recovery, which completes after onResumed',
  withFakeWs(async () => {
    const key = new Uint8Array(32).fill(1);
    const session = new WebSocketSession(reconnecting);
    await session.connect();
    session.setSecret(key);
    session.sessionState.sessionToken = 42n;
    const order: string[] = [];
    session.onResumed = async () => {
      await sleep(5);
      order.push('resumed');
    };
    session.onReady(() => order.push('ready'));

    FakeWs.all[0].serverClose(1006, '', false);
    const waiting = session.waitUntilReady(2000).then(() => order.push('waiter'));
    const request = session.request(0x0300, new Uint8Array([1]), { timeoutMs: 2000, encrypt: false });
    await until(() => FakeWs.all.length === 2);
    await answerResume(FakeWs.all[1], key);
    await waiting;
    assert.deepEqual(order, ['resumed', 'ready', 'waiter']);
    await until(() => FakeWs.all[1].sent.length === 2);
    const sent = Packet.decode(FakeWs.all[1].sent[1]);
    FakeWs.all[1].deliver(plainFrame(0x0300, new Uint8Array([2]), sent.header.sequenceId));
    assert.equal((await request).payload[0], 2);
    await session.disconnect();
  })
);

test(
  'reconnect: a failing recovery callback counts as a failed attempt until reconnecting gives up',
  withFakeWs(async () => {
    const key = new Uint8Array(32).fill(1);
    const session = new WebSocketSession({ ...reconnecting, maxReconnectAttempts: 2 });
    await session.connect();
    session.setSecret(key);
    session.sessionState.sessionToken = 42n;
    session.onResumed = () => {
      throw new Error('login failed');
    };
    FakeWs.all[0].serverClose(1006, '', false);
    const waiting = session.waitUntilReady();
    waiting.catch(() => {});
    await until(() => FakeWs.all.length === 2);
    await answerResume(FakeWs.all[1], key);
    await until(() => FakeWs.all.length === 3);
    await answerResume(FakeWs.all[2], key);
    await assert.rejects(waiting, code(StatusCode.UNAVAILABLE));
    await sleep(40);
    assert.equal(FakeWs.all.length, 3, 'one attempt at a time, two in total');
    assert.equal(session.state, ConnectivityState.TRANSIENT_FAILURE);
  })
);

test(
  'disconnect: during a resume it stays disconnected instead of falling back to a handshake',
  withFakeWs(async () => {
    const session = new WebSocketSession({ url: 'ws://fake.invalid/ws' });
    session.setSecret(new Uint8Array(32).fill(1));
    session.sessionState.sessionToken = 42n;
    const connecting = session.connectWithResume();
    connecting.catch(() => {});
    await until(() => FakeWs.all[0]?.sent.length === 1);
    await session.disconnect();
    await assert.rejects(connecting, code(StatusCode.CANCELLED));
    assert.equal(FakeWs.all.length, 1);
    assert.equal(session.state, ConnectivityState.SHUTDOWN);
  })
);

test(
  'disconnect: while connecting it rejects connect() and the late open is ignored',
  withFakeWs(async () => {
    const session = new WebSocketSession({ url: 'ws://fake.invalid/ws' });
    const connecting = session.connect();
    connecting.catch(() => {});
    await session.disconnect();
    await assert.rejects(connecting, code(StatusCode.CANCELLED));
    await tick();
    await sleep(10);
    assert.equal(session.state, ConnectivityState.SHUTDOWN);
    await session.connect(); // the session is reusable
    assert.equal(session.isConnected, true);
    await session.disconnect();
  })
);

test(
  'keep-alive: several missed PONGs in a row fail the connection; one does not',
  withFakeWs(async () => {
    const session = new WebSocketSession({
      url: 'ws://fake.invalid/ws',
      heartbeatIntervalMs: 5,
      heartbeatTimeoutMs: 100,
      heartbeatMissThreshold: 2,
    });
    await session.connect();
    const ws = FakeWs.all[0];
    await until(() => ws.sent.length === 2); // the first ping timed out, the second is on its way
    assert.equal(session.state, ConnectivityState.READY);
    const pending = session.request(0x0300, null, { timeoutMs: 5000 });
    await assert.rejects(pending, (e: any) => e.details?.reason === ProtocolReason.KEEPALIVE_FAILED);
    assert.equal(session.state, ConnectivityState.TRANSIENT_FAILURE);
  })
);

// ---------------------------------------------------------------------------------------------
// Architecture
// ---------------------------------------------------------------------------------------------

test('architecture: imports only point abstractions <- environment <- codec <- sdk', () => {
  const layers = ['abstractions', 'environment', 'codec', 'sdk'];
  const root = new URL('../../src/', import.meta.url);
  const files = (readdirSync(root, { recursive: true }) as string[]).map((f) => f.replaceAll('\\', '/')).filter((f) => f.endsWith('.ts'));
  assert.ok(files.length > 30);
  for (const file of files.filter((f) => f !== 'index.ts')) {
    const layer = layers.indexOf(file.split('/')[0]);
    assert.ok(layer >= 0, `${file} belongs to no layer`);
    const source = readFileSync(new URL(file, root), 'utf8');
    for (const [, target] of source.matchAll(/from '(\.[^']+)'/g)) {
      const resolved = new URL(target, new URL(file, root)).pathname.slice(root.pathname.length);
      assert.ok(layers.indexOf(resolved.split('/')[0]) <= layer, `${file} must not import ${resolved}`);
      assert.ok(!(file.includes('/internal/') && resolved.includes('/extensions/')), `${file} must not import ${resolved}`);
    }
  }
});
