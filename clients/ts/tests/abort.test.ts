/** Everything that waits gives up when its signal is aborted, and leaves nothing behind. */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  ConnectivityState,
  NalixClient,
  NalixStatus,
  Packet,
  CipherSuiteType,
  ProtocolOpCode,
  ReconnectSupervisor,
  StatusCode,
  WebSocketSession,
  solvePowChallenge,
} from '../src/index.js';
import { FakeWs, HostedSession, WireSession, afterReply, tick, wire, withFakeWs, withHost } from './support.js';

const cancelled = (error: unknown) => error instanceof NalixStatus && error.code === StatusCode.CANCELLED;
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** A signal that counts who listens to it. */
function watchedSignal(): { signal: AbortSignal; abort: () => void; listeners: () => number } {
  const controller = new AbortController();
  const { signal } = controller;
  let listeners = 0;
  const add = signal.addEventListener.bind(signal);
  const remove = signal.removeEventListener.bind(signal);
  signal.addEventListener = ((...args: Parameters<typeof add>) => (listeners++, add(...args))) as typeof add;
  signal.removeEventListener = ((...args: Parameters<typeof remove>) => (listeners--, remove(...args))) as typeof remove;
  return { signal, abort: () => controller.abort(), listeners: () => listeners };
}

/** What a session holds for calls that wait. */
const held = (session: any) => [session._pendingRequests.count, session._routes._streams.size, session._routes._listeners.size];

const waits: Record<string, (session: WireSession, signal: AbortSignal) => Promise<unknown>> = {
  request: (s, signal) => s.request(0x0200, null, { signal, timeoutMs: 0 }),
  requestJson: (s, signal) => s.requestJson(0x0200, {}, { signal, timeoutMs: 0 }),
  ping: (s, signal) => s.ping(0, signal),
  syncTime: (s, signal) => s.syncTime(0, signal),
  rekey: (s, signal) => s.rekey(0, signal),
  updateCipher: (s, signal) => s.updateCipher(CipherSuiteType.Salsa20Poly1305, 0, signal),
  handshake: (s, signal) => s.handshake({ signal, timeoutMs: 0 }),
  resumeSession: (s, signal) => s.resumeSession({ signal, timeoutMs: 0 }),
  waitFor: (s, signal) => s.waitFor(0x0200, undefined, { signal }),
  stream: (s, signal) => s.stream(Packet.create(0x0200), 0x0201, { signal }).next(),
  collectStream: (s, signal) => s.collectStream(Packet.create(0x0200), 0x0201, { signal, timeoutMs: 0 }),
  requestWithStreams: (s, signal) =>
    s.requestWithStreams(Packet.create(0x0200), { OPCODE: 0x0201, decode: (b) => b }, [], { signal, timeoutMs: 0 }),
};

for (const [name, call] of Object.entries(waits)) {
  test(`abort: ${name}() gives up and frees what it holds`, async () => {
    const session = new WireSession();
    session.setSecret(new Uint8Array(32).fill(1));
    session.sessionState.sessionToken = 1n;
    const { signal, abort, listeners } = watchedSignal();
    const waiting = call(session, signal);
    await sleep(1);
    assert.equal(session.sent.length, name === 'waitFor' ? 0 : 1);
    assert.notDeepEqual(held(session), [0, 0, 0]);
    abort();
    await assert.rejects(waiting, cancelled);
    assert.deepEqual([held(session), listeners()], [[0, 0, 0], 0]);

    // One that is aborted before sends nothing.
    session.sent = [];
    await assert.rejects(call(session, signal), cancelled);
    assert.deepEqual([held(session), session.sent.length], [[0, 0, 0], 0]);
  });
}

test('abort: a stream lets go at once, also when nobody asks for the next item', async () => {
  const session = new WireSession();
  const { signal, abort } = watchedSignal();
  const stream = session.stream(Packet.create(0x0200, null, { sequenceId: 9 }), 0x0201, { signal, isEnd: () => false });
  const first = stream.next();
  await sleep(1);
  const item = Packet.create(0x0201, null, { sequenceId: 9 }).encode();
  for (let i = 0; i < 3; i++) session.receive(item);
  await first;
  abort();
  assert.deepEqual(held(session), [0, 0, 0]);
  await assert.rejects(stream.next(), cancelled); // although two more items had arrived
});

test('abort: a stream that ended with its connection no longer listens, also when nobody reads on', async () => {
  const session = new WireSession();
  const { signal, listeners } = watchedSignal();
  const stream = session.stream(Packet.create(0x0200, null, { sequenceId: 9 }), 0x0201, { signal, isEnd: () => false });
  const first = stream.next();
  await sleep(1);
  session.receive(Packet.create(0x0201, null, { sequenceId: 9 }).encode());
  await first;
  (session as any).failInFlight(new NalixStatus(StatusCode.UNAVAILABLE, 'gone'));
  assert.deepEqual([held(session), listeners()], [[0, 0, 0], 0]);
});

test('abort: what was waiting for the session to be ready is not sent any more, however late the abort comes', async () => {
  const calls = [
    (s: WireSession, signal: AbortSignal) => s.request(0x0200, null, { signal, timeoutMs: 0 }),
    (s: WireSession, signal: AbortSignal) => s.stream(Packet.create(0x0200), 0x0201, { signal }).next(),
  ];
  for (const call of calls) {
    for (let ticks = 0; ticks < 12; ticks++) {
      const session = new WireSession();
      let ready = false;
      let release!: () => void;
      Object.defineProperty(session, 'isReady', { get: () => ready });
      session.waitUntilReady = () => new Promise((resolve) => (release = () => ((ready = true), resolve())));
      const { signal, abort } = watchedSignal();
      const waiting = assert.rejects(call(session, signal), cancelled);
      release();
      for (let i = 0; i < ticks; i++) await null;
      const sent = session.sent.length;
      abort();
      await waiting;
      assert.equal(session.sent.length, sent, `sent although aborted, after ${ticks} microtasks`);
    }
  }
});

test('abort: receive() of a channel leaves the item for the next reader', async () => {
  const session = new WireSession();
  const channel = session.channel(0x0201);
  session.receive(Packet.create(0x0201, 'x').encode());
  await assert.rejects(channel.receive({ signal: AbortSignal.abort() }), cancelled);
  assert.equal((await channel.receive()).text(), 'x');
  channel.close();
});

test('abort: a proof of work stops within a moment', async () => {
  const controller = new AbortController();
  const challenge = { nonce: new Uint8Array(32).fill(1), difficulty: 200, timestampTicks: 1n };
  const solving = solvePowChallenge(challenge, undefined, undefined, controller.signal);
  setTimeout(() => controller.abort(), 20);
  const start = performance.now();
  await assert.rejects(solving, cancelled);
  assert.ok(performance.now() - start < 1000);

  // As part of a handshake, where the signal reaches it too.
  const session = new HostedSession();
  session.host.powDifficulty = 60;
  const again = new AbortController();
  const handshake = session.handshake({ signal: again.signal, timeoutMs: 0 });
  await sleep(40);
  again.abort();
  await assert.rejects(handshake, cancelled);
});

test('abort: waitUntilReady() leaves no waiter behind', async () => {
  const supervisor = new ReconnectSupervisor(async () => {}, 0, 60_000);
  supervisor.schedule();
  const { signal, abort, listeners } = watchedSignal();
  const waiting = supervisor.whenRecovered(0, signal);
  abort();
  await assert.rejects(waiting, cancelled);
  assert.deepEqual([(supervisor as any)._waiters.size, listeners()], [0, 0]);
  supervisor.cancel();
});

test('abort: a request waiting for a reconnect leaves no waiter behind', withFakeWs(async () => {
  const session = new WebSocketSession({ url: 'ws://fake', autoReconnect: true, reconnectIntervalMs: 60_000 });
  await session.connect();
  FakeWs.all[0]!.serverClose(1006, '', false);
  const { signal, abort } = watchedSignal();
  const waits = [
    session.waitUntilReady(0, signal),
    session.request(0x0200, null, { signal, timeoutMs: 0 }),
    session.stream(Packet.create(0x0200), 0x0201, { signal }).next(),
  ].map((waiting) => assert.rejects(waiting, cancelled));
  await sleep(1);
  abort();
  await Promise.all(waits);
  const supervisor = (session as any)._reconnectSupervisor;
  assert.deepEqual([supervisor._waiters.size, supervisor.isRecovering], [0, true]);
  await session.disconnect();
}));

// ---- connect() and connectWithResume() -------------------------------------------------------------------------------

test('abort: connect() closes the socket it was opening and does not reconnect', withFakeWs(async () => {
  const session = new WebSocketSession({ url: 'ws://fake', autoReconnect: true, reconnectIntervalMs: 1 });
  await assert.rejects(session.connect({ signal: AbortSignal.abort() }), cancelled);
  assert.equal(FakeWs.all.length, 0);

  const { signal, abort, listeners } = watchedSignal();
  const connecting = session.connect({ signal });
  abort();
  await assert.rejects(connecting, cancelled);
  await sleep(20);
  assert.deepEqual([FakeWs.all.length, FakeWs.all[0]!.closeCalls.length, listeners()], [1, 1, 0]);
  assert.equal(session.state, ConnectivityState.TRANSIENT_FAILURE);

  await session.connect(); // it can be used again
  assert.equal(session.isConnected, true);
  await session.disconnect();
}));

test('abort: connect() goes on for the others that wait for the same connection', withFakeWs(async () => {
  const session = new WebSocketSession({ url: 'ws://fake' });
  const { signal, abort } = watchedSignal();
  const [first, second] = [session.connect({ signal }), session.connect()];
  abort();
  await assert.rejects(first, cancelled);
  await second;
  assert.deepEqual([session.isConnected, FakeWs.all.length], [true, 1]);
  await session.disconnect();
}));

test('abort: connect() during a recovery leaves the recovery running', withFakeWs(async () => {
  const session = new WebSocketSession({ url: 'ws://fake', autoReconnect: true, reconnectIntervalMs: 20 });
  await session.connect();
  FakeWs.all[0]!.serverClose(1006, '', false);
  const { signal, abort } = watchedSignal();
  const connecting = session.connect({ signal });
  abort();
  await assert.rejects(connecting, cancelled);
  await session.waitUntilReady(2000);
  assert.equal(FakeWs.all.length, 3);
  await session.disconnect();
}));

test('abort: connectWithResume() closes the connection the server knows only half', withFakeWs(async () => {
  const session = new WebSocketSession({ url: 'ws://fake', autoReconnect: true, reconnectIntervalMs: 1 });
  const { signal, abort, listeners } = watchedSignal();
  const connecting = session.connectWithResume({ signal });
  while (!FakeWs.all[0]?.sent.length) await sleep(1);
  abort();
  await assert.rejects(connecting, cancelled);
  await sleep(20);
  assert.deepEqual([FakeWs.all.length, FakeWs.all[0]!.closeCalls.length, listeners()], [1, 1, 0]);
  assert.deepEqual([held(session), session.isConnected], [[0, 0, 0], false]);
  await session.disconnect();
}));

test('abort: connectWithResume() does not fall back to a handshake', withFakeWs(async () => {
  const session = new WebSocketSession({ url: 'ws://fake' });
  session.setSecret(new Uint8Array(32).fill(1));
  session.sessionState.sessionToken = 1n;
  const { signal, abort } = watchedSignal();
  const connecting = session.connectWithResume({ signal });
  while (!FakeWs.all[0]?.sent.length) await sleep(1);
  abort();
  await assert.rejects(connecting, cancelled);
  await sleep(10);
  assert.deepEqual([FakeWs.all.length, FakeWs.all[0]!.sent.length], [1, 1]);
  assert.equal(session.hasResumeState, true); // it can still be resumed later
  await session.disconnect();
}));

test('abort: connectWithResume() that shares an automatic attempt leaves it alone', withHost(async (_host, sockets) => {
  const session = await NalixClient.connect({ url: 'ws://fake', autoReconnect: true, reconnectIntervalMs: 1 });
  const { signal, abort } = watchedSignal();
  const calls: Promise<void>[] = [];
  const share = () => calls.push(assert.rejects(session.connectWithResume({ signal }), cancelled));
  session.onStateChange((state) => {
    if (state === ConnectivityState.CONNECTING) share();
    if (state === ConnectivityState.READY) (share(), abort());
  });
  sockets[0].serverClose(1006, '', false);
  await session.waitUntilReady(2000);
  await Promise.all(calls);
  assert.equal(calls.length, 2);
  assert.equal(session.isEncrypted, true);
  assert.deepEqual(sockets.slice(1).map(wire), [['-2']]);
  await session.disconnect();
}));

test('abort: without resumeOnReconnect no attempt needs the resume, so the connection is closed', withHost(async (_host, sockets) => {
  const options = { url: 'ws://fake', autoReconnect: true, reconnectIntervalMs: 1, resumeOnReconnect: false };
  const session = await NalixClient.connect(options);
  const { signal, abort } = watchedSignal();
  let call: Promise<void> | undefined;
  session.onStateChange((state) => {
    if (state === ConnectivityState.READY) call = assert.rejects(session.connectWithResume({ signal }), cancelled);
  });
  sockets[0].serverClose(1006, '', false);
  while (!sockets[1]?.sent.length) await sleep(0);
  abort();
  await call;
  assert.deepEqual([session.isConnected, sockets[1].closeCalls.length], [false, 1]);
  await session.disconnect();
}));

test('abort: NalixClient.connect() leaves no connection', withFakeWs(async () => {
  const { signal, abort } = watchedSignal();
  const connecting = NalixClient.connect({ url: 'ws://fake', autoReconnect: true, reconnectIntervalMs: 1 }, { signal });
  while (!FakeWs.all[0]?.sent.length) await sleep(1);
  abort();
  await assert.rejects(connecting, cancelled);
  await sleep(20);
  assert.deepEqual([FakeWs.all.length, FakeWs.all[0]!.closeCalls.length], [1, 1]);
}));

// ---- Giving up and calling again -------------------------------------------------------------------------------------

for (const [when, frames, resumes] of [['it connects', 0], ['the handshake runs', 1], ['the resume runs', 1, true]] as const) {
  test(`abort: connectWithResume() can be called again at once, given up while ${when}`, withHost(async (_host, sockets) => {
    const session = new WebSocketSession({ url: 'ws://fake' });
    if (resumes) {
      await session.connectWithResume();
      await session.disconnect();
    }
    const { signal, abort } = watchedSignal();
    const first = assert.rejects(session.connectWithResume({ signal }), cancelled);
    const socket = sockets.at(-1)!;
    while (socket.sent.length < frames) await sleep(0);

    abort();
    const again = session.connectWithResume();
    await Promise.all([first, again]);
    assert.deepEqual([socket.closeCalls.length, socket.sent.length], [1, frames]);
    assert.notEqual(sockets.at(-1), socket);
    assert.deepEqual(wire(sockets.at(-1)!), resumes ? ['-2'] : ['-0', '-1', '-3']);
    assert.equal(session.isConnected, true);
    await session.disconnect();
  }));
}

test('abort: at the last moment, connectWithResume() either succeeds or leaves no connection', withHost(async (_host, sockets) => {
  const outcomes = new Set<boolean>();
  for (let microtasks = 0; microtasks < 24; microtasks++) {
    const session = new WebSocketSession({ url: 'ws://fake' });
    let ready = 0;
    session.onReady(() => ready++);
    await session.connect();
    const { signal, abort } = watchedSignal();
    afterReply(sockets.at(-1)!, ProtocolOpCode.SESSION_ESTABLISHED, microtasks, abort);
    const succeeded = await session.connectWithResume({ signal }).then(() => true, () => false);
    await tick();
    assert.deepEqual([session.isConnected, ready], succeeded ? [true, 1] : [false, 0], `after ${microtasks} microtasks`);
    outcomes.add(succeeded);
    await session.disconnect();
  }
  assert.equal(outcomes.size, 2);
}));

test('abort: a listener that is told that the session is ready comes too late', withHost(async () => {
  for (const what of ['connect', 'connectWithResume'] as const) {
    const session = new WebSocketSession({ url: 'ws://fake' });
    const { signal, abort, listeners } = watchedSignal();
    session.onStateChange((state) => {
      if (what === 'connect' && state === ConnectivityState.READY) abort();
    });
    session.onReady(abort);
    await session[what]({ signal });
    await tick();
    assert.deepEqual([session.isConnected, listeners()], [true, 0]);
    await session.disconnect();
  }
}));

test('abort: one who joins a call and gives up at once does not end it', withHost(async () => {
  for (const what of ['connect', 'connectWithResume'] as const) {
    const session = new WebSocketSession({ url: 'ws://fake' });
    session.onStateChange((state) => {
      if (state !== ConnectivityState.CONNECTING) return;
      const { signal, abort } = watchedSignal();
      session[what]({ signal }).catch(() => {});
      abort();
    });
    await session[what]();
    assert.equal(session.isConnected, true);
    await session.disconnect();
  }
}));

test('abort: a listener that gives up on CONNECTING and connects again keeps its own connection', withFakeWs(async () => {
  const session = new WebSocketSession({ url: 'ws://fake' });
  const { signal, abort } = watchedSignal();
  let again: Promise<void> | undefined;
  session.onStateChange((state) => {
    if (state !== ConnectivityState.CONNECTING || again) return;
    abort();
    again = session.connect();
  });
  await assert.rejects(session.connect({ signal }), cancelled);
  await again;
  assert.deepEqual([session.isConnected, FakeWs.all.length], [true, 1]);
  await session.disconnect();
}));
