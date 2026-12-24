/** Connecting, losing the connection and authenticating it again, against a mock host behind fake WebSockets. */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  ConnectivityState,
  ControlType,
  HandshakeX25519,
  NalixClient,
  NalixStatus,
  Packet,
  PacketFlags,
  ProtocolOpCode,
  ProtocolReason,
  ReconnectSupervisor,
  StatusCode,
  WebSocketSession,
  WebSocketSessionOptions,
} from '../src/index.js';
import { FakeWs, MockHost, plainFrame, serverFrame, withFakeWs } from './support.js';

const ECHO = 0x0300;
const status = (code: StatusCode) => (error: unknown) => error instanceof NalixStatus && error.code === code;
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function until(condition: () => boolean): Promise<void> {
  for (let i = 0; i < 1000 && !condition(); i++) await sleep(1);
  assert.ok(condition(), `timed out waiting for ${condition}`);
}

/** The opcodes a socket carried, those in plaintext marked with a minus sign. */
const wire = (socket: FakeWs) =>
  socket.sent.map((bytes) => {
    const { opcode, flags } = Packet.decode(bytes).header;
    return `${flags & PacketFlags.ENCRYPTED ? '' : '-'}${opcode.toString(16)}`;
  });

const HANDSHAKE = ['-0', '-3']; // SESSION_INIT and SESSION_PROOF; the server key is known already
const RESUME = '-2';

/** Runs a test with sockets that lead to one host, which echoes application packets it can decrypt. */
function withHost(run: (host: MockHost, sockets: FakeWs[]) => Promise<void>, onFrame?: (socket: FakeWs, opcode: number) => boolean) {
  return withFakeWs(async () => {
    const host = new MockHost((bytes) => FakeWs.all.at(-1)!.deliver(bytes));
    (globalThis as any).WebSocket = class extends FakeWs {
      override send(bytes: Uint8Array) {
        super.send(bytes);
        const { opcode, flags, sequenceId } = Packet.decode(bytes).header;
        if (onFrame?.(this, opcode)) return;
        if (opcode < 0x0100) return host.onFrame(bytes);
        assert.ok(flags & PacketFlags.ENCRYPTED, 'application packets must be encrypted');
        setTimeout(() => this.deliver(serverFrame(opcode, new Uint8Array([7]), host.sessionKey!, ++host.sendSeq, sequenceId)), 1);
      }
    };
    await run(host, FakeWs.all);
  });
}

const options: WebSocketSessionOptions = { url: 'ws://fake.invalid/ws', autoReconnect: true, reconnectIntervalMs: 2 };

test(
  'recovery: a handshake that is cut halfway is done again, never skipped',
  withHost(
    async (host, sockets) => {
      const session = await NalixClient.connect(options);
      host.resumeReason = ProtocolReason.SESSION_EXPIRED;
      let logins = 0;
      const encryptedWhenReady: boolean[] = [];
      session.onReauthenticate = () => void logins++;
      session.onReady(() => encryptedWhenReady.push(session.isEncrypted));

      sockets[0].serverClose(1006, '', false);
      const reply = await session.request(ECHO, 'secret', { timeoutMs: 2000 });
      assert.equal(reply.payload[0], 7);
      assert.deepEqual(sockets.slice(1).map(wire), [[RESUME], HANDSHAKE, [...HANDSHAKE, '300']]);
      assert.deepEqual([logins, encryptedWhenReady], [1, [true]]);
      await session.disconnect();
    },
    (socket, opcode) => {
      if (opcode !== ProtocolOpCode.SESSION_PROOF || FakeWs.all.indexOf(socket) !== 2) return false;
      socket.serverClose(1006, '', false);
      return true;
    }
  )
);

test(
  'recovery: a first handshake that is cut is done by the reconnect',
  withHost(
    async (_host, sockets) => {
      const session = new WebSocketSession(options);
      await session.connect();
      await assert.rejects(session.handshake(), status(StatusCode.UNAVAILABLE));
      await session.waitUntilReady(2000);
      assert.equal(session.isEncrypted, true);
      assert.equal(sockets.length, 2);
      await session.disconnect();
    },
    (socket, opcode) => {
      if (opcode !== ProtocolOpCode.SESSION_PROOF || FakeWs.all.indexOf(socket) !== 0) return false;
      socket.serverClose(1006, '', false);
      return true;
    }
  )
);

test(
  'recovery: a session that was only connected is only reopened',
  withHost(async (_host, sockets) => {
    const session = new WebSocketSession(options);
    await session.connect();
    sockets[0].serverClose(1006, '', false);
    await session.waitUntilReady(2000);
    session.send(ProtocolOpCode.SYSTEM_TIMESYNC);
    assert.deepEqual(wire(sockets[1]), ['-4']);
    await session.disconnect();
  }, () => true)
);

test(
  'recovery: packets sent while the connection is open but not authenticated wait or are refused',
  withHost(async (_host, sockets) => {
    const session = await NalixClient.connect(options);
    const results: Promise<unknown>[] = [];
    const order: string[] = [];
    session.onStateChange((state) => {
      if (state !== ConnectivityState.READY) return;
      assert.equal(session.isConnected, true);
      results.push(session.request(ECHO, 'a', { timeoutMs: 2000 }).then(() => order.push('request')));
      results.push(session.stream(Packet.create(0x0301), 0x0301, { isEnd: () => true }).next().then(() => order.push('stream')));
      try {
        session.send(ECHO, 'b');
        order.push('sent');
      } catch (error) {
        assert.ok(status(StatusCode.UNAVAILABLE)(error));
      }
    });
    session.onResumed = async () => {
      await session.request(ECHO, 'login', { timeoutMs: 2000 });
      order.push('resumed');
    };

    sockets[0].serverClose(1006, '', false);
    await until(() => results.length === 2);
    await Promise.all(results);
    assert.deepEqual(order, ['resumed', 'request', 'stream']);
    assert.deepEqual(wire(sockets[1]), [RESUME, '300', '300', '301']);
    await session.disconnect();
  })
);

test(
  'recovery: a rekey() that had to wait starts from the key of the new session',
  withHost(async (host, sockets) => {
    const session = await NalixClient.connect(options);
    host.resumeReason = ProtocolReason.SESSION_EXPIRED;
    let rekey: Promise<void> | undefined;
    session.onStateChange((state) => {
      if (state === ConnectivityState.READY) rekey ??= session.rekey(30);
    });
    sockets[0].serverClose(1006, '', false);
    await until(() => rekey !== undefined);
    await assert.rejects(rekey!, status(StatusCode.DEADLINE_EXCEEDED)); // the mock host does not acknowledge it
    assert.deepEqual(session.sessionState.secret, HandshakeX25519.deriveRekeySecret(host.sessionKey!));
    await session.disconnect();
  })
);

test(
  'recovery: without resumeOnReconnect the application authenticates, and nothing is held back',
  withHost(async (_host, sockets) => {
    const session = await NalixClient.connect({ ...options, resumeOnReconnect: false });
    sockets[0].serverClose(1006, '', false);
    await session.waitUntilReady(2000);
    session.send(ECHO);
    assert.deepEqual(wire(sockets[1]), ['300']);
    await session.disconnect();
  })
);

test(
  'recovery: a connect() of the application takes it over, and waiting requests still wait for the authentication',
  withHost(
    async (host, sockets) => {
      const session = await NalixClient.connect({ ...options, reconnectIntervalMs: 60_000 });
      host.resumeReason = ProtocolReason.SESSION_EXPIRED;
      sockets[0].serverClose(1006, '', false);
      const request = session.request(ECHO, 'secret', { timeoutMs: 5000 });
      await session.connect();
      await sleep(5);
      assert.deepEqual(wire(sockets[1]), []);
      await session.connectWithResume();
      await request;
      assert.deepEqual(sockets.slice(1).map(wire), [[RESUME], [...HANDSHAKE, '300']]);
      await session.disconnect();
    }
  )
);

test(
  'resume: when the connection is replaced, requests fail and channels go on',
  withHost(async (host, sockets) => {
    const session = await NalixClient.connect({ url: options.url });
    host.resumeReason = ProtocolReason.SESSION_EXPIRED;
    await session.disconnect();
    await session.connect();
    const pushes = session.channel(0x0400);
    host.onFrame = ((onFrame) => (bytes: Uint8Array) => {
      if (Packet.decode(bytes).opcode !== ProtocolOpCode.SYSTEM_TIMESYNC) onFrame(bytes);
    })(host.onFrame.bind(host));
    const lost = session.ping(0);
    const resuming = session.connectWithResume();
    await assert.rejects(lost, status(StatusCode.UNAVAILABLE));
    assert.equal((await resuming).resumed, false);
    sockets.at(-1)!.deliver(serverFrame(0x0400, new Uint8Array([9]), host.sessionKey!, ++host.sendSeq));
    assert.equal((await pushes.receive({ timeoutMs: 1000 })).payload[0], 9);
    await session.disconnect();
  })
);

test(
  'recovery: ping() and syncTime() do not count the wait for the reconnect',
  withHost(
    async (_host, sockets) => {
      const session = await NalixClient.connect({ ...options, reconnectIntervalMs: 400 });
      sockets[0].serverClose(1006, '', false);
      const [rttMs, sync] = await Promise.all([session.ping(5000), session.syncTime(5000)]);
      assert.equal(sockets.length, 2);
      assert.ok(rttMs < 150 && sync.rttMs < 150 && Math.abs(sync.offsetMs) < 100, `${rttMs} ${sync.rttMs} ${sync.offsetMs}`);
      await session.disconnect();
    },
    (socket, opcode) => {
      if (opcode !== ProtocolOpCode.SYSTEM_TIMESYNC) return false;
      const sequenceId = Packet.decode(socket.sent.at(-1)!).sequenceId;
      for (const type of [ControlType.PONG, ControlType.TIMESYNCRESPONSE]) {
        const payload = new Uint8Array(17);
        payload[0] = type;
        new DataView(payload.buffer).setBigInt64(1, BigInt(Date.now()), true);
        setTimeout(() => socket.deliver(plainFrame(opcode, payload, sequenceId)), 1);
      }
      return true;
    }
  )
);

// ---- connect() and disconnect() overlapping --------------------------------------------------------------------------

test('connect: right after close() it opens a new connection', withFakeWs(async () => {
  const session = new WebSocketSession({ url: 'ws://fake' });
  const first = session.connect();
  session.close();
  const second = session.connect();
  assert.notEqual(first, second);
  assert.equal(session.connect(), second);
  await assert.rejects(first, status(StatusCode.CANCELLED));
  await second;
  assert.deepEqual([session.state, FakeWs.all.length], [ConnectivityState.READY, 2]);
  await session.disconnect();
}));

test('connect: a listener that closes the session on CONNECTING prevents the connection', withFakeWs(async () => {
  const session = new WebSocketSession({ url: 'ws://fake', autoReconnect: true });
  const sub = session.onStateChange((state) => state === ConnectivityState.CONNECTING && session.close());
  await assert.rejects(session.connect(), status(StatusCode.CANCELLED));
  assert.deepEqual([session.state, FakeWs.all.length], [ConnectivityState.SHUTDOWN, 0]);

  // One that connects again at once keeps the second attempt.
  sub.unsubscribe();
  let again: Promise<void> | undefined;
  let closed = false;
  session.onStateChange((state) => {
    if (state === ConnectivityState.CONNECTING && !closed) {
      closed = true;
      session.close();
      again = session.connect();
    }
  });
  await assert.rejects(session.connect(), status(StatusCode.CANCELLED));
  assert.equal(session.connect(), again);
  await again;
  assert.deepEqual([session.isConnected, FakeWs.all.length], [true, 1]);
  await session.disconnect();
}));

test('connect: a listener that closes the session on READY stops it for good', withFakeWs(async () => {
  const session = new WebSocketSession({ url: 'ws://fake', heartbeatIntervalMs: 1 });
  session.setSecret(new Uint8Array(32).fill(1));
  session.sessionState.sessionToken = 1n;
  session.onStateChange((state) => state === ConnectivityState.READY && session.close());
  let probes = 0;
  Object.defineProperty(session, 'isNegotiating', { get: () => (probes++, true) });
  Object.defineProperty(session, 'isReady', { get: () => (probes++, false) });
  await assert.rejects(session.connectWithResume(), status(StatusCode.CANCELLED));
  await sleep(20);
  assert.deepEqual([session.state, FakeWs.all.length, probes], [ConnectivityState.SHUTDOWN, 1, 0]);
}));

test('connect: after close() during a reconnect attempt, auto-reconnect is armed again', withFakeWs(async () => {
  const session = new WebSocketSession(options);
  await session.connect();
  FakeWs.all[0].serverClose(1006, '', false);
  await until(() => FakeWs.all.length === 2);
  session.close();
  const connecting = session.connect();
  FakeWs.all[2].onerror!({});
  await assert.rejects(connecting, status(StatusCode.UNAVAILABLE));
  await session.waitUntilReady(2000);
  assert.equal(session.isConnected, true);
  await session.disconnect();
}));

test('NalixClient.connect(): when it rejects, no session stays behind', withFakeWs(async () => {
  const failing = NalixClient.connect(options);
  FakeWs.all[0].onerror!({});
  await assert.rejects(failing, status(StatusCode.UNAVAILABLE));
  await sleep(20);
  assert.equal(FakeWs.all.length, 1);

  await assert.rejects(NalixClient.connect({ ...options, connectTimeoutMs: 20 }), status(StatusCode.DEADLINE_EXCEEDED));
  await sleep(20);
  assert.equal(FakeWs.all.length, 2);
  assert.equal(FakeWs.all[1].closeCalls.length, 1);
}));

test('disconnect: a request that waits to retry is cancelled and not sent again', withFakeWs(async () => {
  const session = new WebSocketSession({ url: 'ws://fake' });
  await session.connect();
  const request = session.request(ECHO, null, { timeoutMs: 5, retryCount: 1, retryDelayMs: 30 });
  let failure: unknown;
  request.catch((error) => (failure = error));
  await sleep(15); // timed out, now waiting
  session.close();
  await sleep(0);
  assert.ok(status(StatusCode.CANCELLED)(failure));
  await session.connect();
  await sleep(50);
  assert.deepEqual(FakeWs.all.map((s) => s.sent.length), [1, 0]);
  await session.disconnect();
}));

// ---- Giving up and coming back online ---------------------------------------------------------------------------------

test('reconnect: giving up is reported once', withFakeWs(async () => {
  const session = new WebSocketSession({ ...options, maxReconnectAttempts: 2 });
  const errors: NalixStatus[] = [];
  session.onError((error) => errors.push(error));
  await session.connect();
  (globalThis as any).WebSocket = class {
    static OPEN = 1;
    constructor() {
      throw new Error('offline');
    }
  };
  FakeWs.all[0].serverClose(1006, '', false);
  await assert.rejects(session.waitUntilReady(2000), status(StatusCode.UNAVAILABLE));
  await assert.rejects(session.connect());
  assert.deepEqual(errors.map((e) => e.message), ['UNAVAILABLE: Auto-reconnect gave up after 2 attempt(s)']);
  assert.equal(session.state, ConnectivityState.TRANSIENT_FAILURE);
}));

test('reconnect: a listener that closes the session when it gave up leaves it closed', withFakeWs(async () => {
  const session = new WebSocketSession({ ...options, maxReconnectAttempts: 1 });
  await session.connect();
  const closed = new Promise<void>((resolve) => session.onError(() => (session.close(), resolve())));
  FakeWs.all[0].serverClose(1006, '', false);
  await until(() => FakeWs.all.length === 2);
  FakeWs.all[1].onerror!({});
  await closed;
  await sleep(0);
  assert.equal(session.state, ConnectivityState.SHUTDOWN);
}));

test('disconnectGracefully: while the connection is down it stops auto-reconnect', withFakeWs(async () => {
  const session = new WebSocketSession({ ...options, reconnectIntervalMs: 10 });
  await session.connect();
  FakeWs.all[0].serverClose(1006, '', false);
  await session.disconnectGracefully();
  await sleep(40);
  assert.deepEqual([session.state, FakeWs.all.length], [ConnectivityState.SHUTDOWN, 1]);
}));

test('reconnect: by default it never gives up', () => {
  const { maxReconnectAttempts, reconnectIntervalMs } = new WebSocketSession('ws://fake').config;
  assert.deepEqual([maxReconnectAttempts, reconnectIntervalMs], [0, 500]); // as in the C# and native clients
  const supervisor = new ReconnectSupervisor(async () => {}, maxReconnectAttempts, 60_000);
  for (let i = 0; i < 20; i++) {
    assert.equal(supervisor.schedule(), true);
    supervisor.dropAttempt();
  }
  supervisor.cancel();
});

test('reconnect: a browser that comes back online reconnects at once', async () => {
  const target = new EventTarget();
  let listeners = 0;
  const scope = globalThis as any;
  scope.addEventListener = (type: string, listener: () => void) => (listeners++, target.addEventListener(type, listener));
  scope.removeEventListener = (type: string, listener: () => void) => (listeners--, target.removeEventListener(type, listener));
  try {
    let attempts = 0;
    const supervisor = new ReconnectSupervisor(async () => void attempts++, 0, 60_000);
    supervisor.schedule();
    assert.equal(listeners, 1);
    target.dispatchEvent(new Event('online'));
    target.dispatchEvent(new Event('online'));
    assert.deepEqual([attempts, listeners, supervisor.attempts], [1, 0, 1]);
    supervisor.schedule();
    supervisor.cancel();
    assert.equal(listeners, 0);
  } finally {
    delete scope.addEventListener;
    delete scope.removeEventListener;
  }
});
