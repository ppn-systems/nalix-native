/** What happens on the paths that a healthy server and a careful caller never take. */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  CipherSuiteType,
  ConnectivityState,
  ControlFlags,
  ControlType,
  EnvelopeHeader,
  FrameCipher,
  NalixStatus,
  Packet,
  ProtocolAdvice,
  ProtocolOpCode,
  ProtocolReason,
  SequenceCounter,
  StatusCode,
  WebSocketSession,
  decodeDirective,
  decodePowChallenge,
  directiveToStatus,
  solvePowChallenge,
} from '../src/index.js';
import { AsyncQueue } from '../src/sdk/transport/internal/async-queue.js';
import { onAbort, throwIfAborted } from '../src/sdk/transport/internal/abort.js';
import { KeepAliveMonitor } from '../src/sdk/transport/internal/keep-alive-monitor.js';
import { toOutcome } from '../src/sdk/options/request-outcome.js';
import { FakeWs, HostedSession, WireSession, controlPayload, plainFrame, tick, withFakeWs } from './support.js';

const status = (code: StatusCode) => (error: unknown) => error instanceof NalixStatus && error.code === code;

const directive = (reason: ProtocolReason, control = 0) => ({
  type: ControlType.FAIL, reason, action: ProtocolAdvice.NONE, control, arg0: 0, arg1: 0, arg2: 0, sequenceId: 1,
});

test('directive: every reason becomes the status that tells the caller what to do', () => {
  const expected: [StatusCode, ProtocolReason[]][] = [
    [StatusCode.RESOURCE_EXHAUSTED, [
      ProtocolReason.RATE_LIMITED, ProtocolReason.THROTTLED, ProtocolReason.OVERLOADED, ProtocolReason.RESOURCE_LIMIT,
      ProtocolReason.CONNECTION_LIMIT, ProtocolReason.CREDIT_EXHAUSTED, ProtocolReason.WINDOW_EXCEEDED, ProtocolReason.SLOW_CONSUMER,
    ]],
    [StatusCode.UNAUTHENTICATED, [ProtocolReason.UNAUTHENTICATED, ProtocolReason.TOKEN_EXPIRED, ProtocolReason.TOKEN_REVOKED]],
    [StatusCode.PERMISSION_DENIED, [ProtocolReason.UNAUTHORIZED, ProtocolReason.FORBIDDEN]],
    [StatusCode.DEADLINE_EXCEEDED, [ProtocolReason.TIMEOUT]],
    [StatusCode.UNAVAILABLE, [ProtocolReason.SERVER_SHUTDOWN, ProtocolReason.SERVICE_UNAVAILABLE, ProtocolReason.MAINTENANCE]],
    [StatusCode.ABORTED, [ProtocolReason.NONE, 0xfffe as ProtocolReason]],
  ];
  for (const [code, reasons] of expected) {
    for (const reason of reasons) {
      const result = directiveToStatus(directive(reason));
      assert.equal(result.code, code, ProtocolReason[reason]);
      assert.equal(result.details?.reason, reason);
      assert.equal(result.details?.transient, false);
    }
  }
  assert.equal(directiveToStatus(directive(ProtocolReason.NONE, ControlFlags.IS_TRANSIENT)).code, StatusCode.UNAVAILABLE);
});

test('directive: other packets and short payloads are refused, and subscribers still see the packet', () => {
  assert.throws(() => decodeDirective(Packet.create(1, new Uint8Array(15))), status(StatusCode.INVALID_ARGUMENT));
  const short = Packet.create(ProtocolOpCode.SYSTEM_DIRECTIVE, new Uint8Array(14));
  assert.throws(() => decodeDirective(short), status(StatusCode.DATA_LOSS));

  const session = new WireSession();
  const seen: number[] = [];
  session.on(ProtocolOpCode.SYSTEM_DIRECTIVE, (packet: Packet) => void seen.push(packet.payload.length));
  session.receive(plainFrame(ProtocolOpCode.SYSTEM_DIRECTIVE, new Uint8Array(14), 1));
  assert.deepEqual(seen, [14]);
});

test('cipher: wrong keys, suites and sizes are refused before anything is decrypted', () => {
  const key = new Uint8Array(32).fill(1);
  const envelope = FrameCipher.encrypt(new Uint8Array(0), key, 1);
  assert.equal(envelope.length, 12 + 12 + 16);
  for (const size of [0, 16, 31, 33]) {
    assert.throws(() => FrameCipher.encrypt(envelope, new Uint8Array(size), 1), status(StatusCode.INVALID_ARGUMENT));
    assert.throws(() => FrameCipher.decrypt(envelope, new Uint8Array(size)), status(StatusCode.INVALID_ARGUMENT));
  }
  for (const suite of [CipherSuiteType.None, CipherSuiteType.Chacha20, CipherSuiteType.Salsa20, 99 as CipherSuiteType]) {
    assert.throws(() => FrameCipher.encrypt(envelope, key, 1, suite), NalixStatus);
  }
  for (let size = 0; size < envelope.length; size++) {
    assert.throws(() => FrameCipher.decrypt(envelope.subarray(0, size), key), NalixStatus);
  }
  const wrongNonce = envelope.slice();
  wrongNonce[7] = 8;
  assert.throws(() => FrameCipher.decrypt(wrongNonce, key), status(StatusCode.INVALID_ARGUMENT));
  assert.throws(() => new EnvelopeHeader().encode(new Uint8Array(11)), status(StatusCode.RESOURCE_EXHAUSTED));
  assert.throws(() => new EnvelopeHeader().encode(new Uint8Array(20), 9), status(StatusCode.RESOURCE_EXHAUSTED));
});

test('proof of work: a short challenge and an impossible difficulty are refused', async () => {
  assert.throws(() => decodePowChallenge(new Uint8Array(72)), NalixStatus);
  await assert.rejects(solvePowChallenge({ nonce: new Uint8Array(32), difficulty: 257, timestampTicks: 0n }), status(StatusCode.INVALID_ARGUMENT));
  assert.equal(await solvePowChallenge({ nonce: new Uint8Array(32), difficulty: 0, timestampTicks: 0n }), 0);
});

test('sequence counter: frames that arrive late count once, and those beyond the window never', () => {
  const counter = new SequenceCounter();
  assert.equal(counter.isValid(0, 32), false);
  counter.updateTo(100);
  counter.updateTo(50); // far behind: must not mark anything
  counter.updateTo(98);
  assert.deepEqual([100, 99, 98, 69, 68, 50].map((n) => counter.isValid(n, 32)), [false, true, false, true, false, false]);
  assert.equal(counter.isValid(68, 64), false); // the bitmap knows only 32 numbers
  assert.equal(counter.isValid(99), false);
  counter.updateTo(200);
  assert.deepEqual([200, 199, 169].map((n) => counter.isValid(n, 32)), [false, true, true]);
  assert.equal(new SequenceCounter(0xffffffff - 10).isApproachingOverflow(), true);
  assert.equal(counter.isApproachingOverflow(), false);
});

test('queue: what arrived before the end can be read, then every reader gets the reason', async () => {
  const queue = new AsyncQueue<number>();
  const reason = new NalixStatus(StatusCode.UNAVAILABLE, 'gone');
  const early = queue.read();
  queue.push(1);
  queue.push(2);
  queue.end(reason);
  queue.end(new NalixStatus(StatusCode.INTERNAL, 'later'));
  queue.push(3);
  assert.deepEqual([await early, queue.tryRead()], [1, 2]);
  assert.throws(() => queue.tryRead(), reason);
  await assert.rejects(queue.read(), reason);

  const waiting = new AsyncQueue<number>();
  const aborted = AbortSignal.abort();
  await assert.rejects(waiting.read({ signal: aborted }), status(StatusCode.CANCELLED));
  await assert.rejects(waiting.read({ timeoutMs: 5 }), status(StatusCode.DEADLINE_EXCEEDED));
  waiting.push(4); // a reader that gave up does not swallow it
  assert.equal(await waiting.read(), 4);
});

test('abort: a signal that is aborted already counts at once, and one that is let go never', () => {
  assert.throws(() => throwIfAborted(AbortSignal.abort()), status(StatusCode.CANCELLED));
  assert.doesNotThrow(() => throwIfAborted(undefined));
  let calls = 0;
  onAbort(AbortSignal.abort(), () => calls++);
  assert.equal(calls, 1);
  const controller = new AbortController();
  onAbort(controller.signal, () => calls++)();
  controller.abort();
  assert.equal(calls, 1);
});

test('keep-alive: a ping that fails after stop() is not counted', async () => {
  let fail: (error: Error) => void = () => {};
  let failures = 0;
  let pings = 0;
  const monitor = new KeepAliveMonitor(
    {
      isConnected: true,
      isNegotiating: false,
      ping: () => new Promise((_, reject) => ((pings += 1), (fail = reject))),
      onKeepAliveFailed: () => void (failures += 1),
    },
    { intervalMs: 1, timeoutMs: 1, missThreshold: 1 }
  );
  monitor.start();
  await new Promise((r) => setTimeout(r, 15));
  assert.equal(pings, 1);
  monitor.stop();
  fail(new Error('late'));
  await new Promise((r) => setTimeout(r, 15));
  assert.deepEqual([failures, pings], [0, 1]);
});

test('outcome: failures are sorted by what the caller can do about them', async () => {
  const kind = async (error: unknown) => (await toOutcome(Promise.reject(error))).kind;
  assert.equal(await kind(new NalixStatus(StatusCode.DEADLINE_EXCEEDED, '')), 'timeout');
  assert.equal(await kind(new NalixStatus(StatusCode.UNAVAILABLE, '')), 'unavailable');
  assert.equal(await kind(new NalixStatus(StatusCode.CANCELLED, '')), 'cancelled');
  assert.equal(await kind(new NalixStatus(StatusCode.DATA_LOSS, '')), 'failed');
  assert.equal(await kind(directiveToStatus(directive(ProtocolReason.TIMEOUT))), 'rejected');
  await assert.rejects(kind(new NalixStatus(StatusCode.INVALID_ARGUMENT, 'mistake')), status(StatusCode.INVALID_ARGUMENT));
  await assert.rejects(kind(new TypeError('mistake')), TypeError);
});

/** Has a session key and a token, as after a handshake. */
async function established(options: Record<string, unknown> = {}): Promise<HostedSession> {
  const session = new HostedSession(options);
  await session.handshake();
  return session;
}

test('resume: a rejected resume without the fallback is an error with the reason of the host', async () => {
  const session = await established({ resumeFallbackToHandshake: false });
  session.host.resumeReason = ProtocolReason.SESSION_EXPIRED;
  await assert.rejects(session.connectWithResume(), (error: unknown) =>
    status(StatusCode.UNAVAILABLE)(error) && (error as NalixStatus).details?.reason === ProtocolReason.SESSION_EXPIRED);
});

test('resume: no answer and no connection are reasons, and a closed session refuses at once', async () => {
  const session = await established();
  const answer = session.host.onFrame.bind(session.host);
  session.host.onFrame = () => {};
  assert.equal(await session.resumeSession({ timeoutMs: 10 }), ProtocolReason.TIMEOUT);
  session.failNextSend = true;
  assert.equal(await session.resumeSession({ timeoutMs: 1000 }), ProtocolReason.NETWORK_ERROR);
  session.host.onFrame = answer;
  assert.equal(await session.resumeSession({ timeoutMs: 1000 }), ProtocolReason.NONE);

  session.close();
  await assert.rejects(session.resumeSession(), status(StatusCode.FAILED_PRECONDITION));
  await assert.rejects(session.handshake(), status(StatusCode.FAILED_PRECONDITION));
});

test('resume: switched off, it does a handshake and says so', async () => {
  const session = await established({ resumeEnabled: false });
  assert.deepEqual(await session.connectWithResume(), { resumed: false, reason: ProtocolReason.LOCAL_POLICY });
});

test('handshake: replies that are too short or prove nothing are refused', async () => {
  const cut = async (opcode: ProtocolOpCode, size: number) => {
    const session = new HostedSession();
    const receive = session.receive.bind(session);
    session.receive = (bytes) => {
      const packet = Packet.decode(bytes);
      receive(packet.opcode === opcode ? plainFrame(opcode, packet.payload.slice(0, size), packet.sequenceId) : bytes);
    };
    await assert.rejects(session.handshake({ timeoutMs: 1000 }), status(StatusCode.INVALID_ARGUMENT));
    assert.equal(session.isEncrypted, false);
  };
  await cut(ProtocolOpCode.SESSION_CHALLENGE, 95);
  await cut(ProtocolOpCode.SESSION_TOFU, 31);

  const forged = new HostedSession();
  forged.host.forgeFinishProof = true;
  await assert.rejects(forged.handshake({ timeoutMs: 1000 }), status(StatusCode.UNAUTHENTICATED));
  assert.equal(forged.isEncrypted, false);

  const other = new HostedSession({ serverPublicKey: new HostedSession().host.staticKey.publicKey });
  await assert.rejects(other.handshake({ timeoutMs: 1000 }), status(StatusCode.UNAUTHENTICATED));
});

test('inbound: a frame above the limit is reported and dropped', () => {
  const session = new WireSession({ maxMessageSize: 1024 });
  const errors: NalixStatus[] = [];
  const packets: Packet[] = [];
  session.onError((error: NalixStatus) => void errors.push(error));
  session.on(0x0200, (packet: Packet) => void packets.push(packet));
  session.receive(plainFrame(0x0200, new Uint8Array(1024 - 6)));
  session.receive(plainFrame(0x0200, new Uint8Array(1024 - 5)));
  session.receive(new Uint8Array(5));
  assert.equal(packets.length, 1);
  assert.equal(errors[0]?.code, StatusCode.RESOURCE_EXHAUSTED);
  assert.equal(errors.length, 2);
});

test('websocket: text frames are ignored, and views count like buffers', withFakeWs(async () => {
  const session = new WebSocketSession({ url: 'ws://fake', autoReconnect: false, heartbeatIntervalMs: 0 });
  await session.connect();
  const packets: Packet[] = [];
  const errors: NalixStatus[] = [];
  session.on(0x0200, (packet: Packet) => void packets.push(packet));
  session.onError((error: NalixStatus) => void errors.push(error));
  const socket = FakeWs.all[0]!;
  const frame = plainFrame(0x0200, new Uint8Array([1, 2]));
  const padded = new Uint8Array([9, ...frame, 9]);
  socket.onmessage!({ data: 'text' as unknown as ArrayBuffer });
  socket.onmessage!({ data: padded.subarray(1, 1 + frame.length) as unknown as ArrayBuffer });
  assert.deepEqual([packets.map((p) => [...p.payload]), errors], [[[1, 2]], []]);

  await session.disconnect();
  socket.deliver(frame); // too late
  assert.equal(packets.length, 1);
}));

test('websocket: a connection that cannot be opened is an error with the right code', withFakeWs(async () => {
  const connect = async (behave: (socket: FakeWs) => void, connectTimeoutMs = 1000) => {
    const session = new WebSocketSession({ url: 'ws://fake', autoReconnect: false, connectTimeoutMs });
    const connecting = session.connect();
    behave(FakeWs.all.at(-1)!);
    const error = await connecting.then(() => assert.fail('connected'), (e: unknown) => e as NalixStatus);
    assert.equal(session.state, ConnectivityState.TRANSIENT_FAILURE);
    assert.throws(() => session.send(Packet.create(0x0200)), NalixStatus);
    return error.code;
  };
  assert.equal(await connect((s) => s.onerror!({})), StatusCode.UNAVAILABLE);
  assert.equal(await connect((s) => s.serverClose(1006, '', false)), StatusCode.UNAVAILABLE);
  assert.equal(await connect((s) => (s.onopen = null), 10), StatusCode.DEADLINE_EXCEEDED);

  (globalThis as any).WebSocket = class {
    constructor() {
      throw new SyntaxError('bad URL');
    }
  };
  await assert.rejects(new WebSocketSession({ url: 'ws://fake', autoReconnect: false }).connect(), status(StatusCode.INTERNAL));
  (globalThis as any).WebSocket = undefined;
  await assert.rejects(new WebSocketSession({ url: 'ws://fake', autoReconnect: false }).connect(), status(StatusCode.UNAVAILABLE));
}));

test('control: an error that is no proof-of-work request does not start one', async () => {
  const session = new HostedSession();
  session.host.onFrame = () =>
    void setTimeout(() => session.receive(plainFrame(ProtocolOpCode.SYSTEM_CONTROL, controlPayload(ControlType.ERROR, ProtocolReason.TIMEOUT), 0)), 1);
  await assert.rejects(session.handshake({ timeoutMs: 30 }), status(StatusCode.DEADLINE_EXCEEDED));
  await tick();
  assert.equal(session.sent.length, 1);
});
