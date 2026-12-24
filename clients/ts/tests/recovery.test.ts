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
import { FakeWs, afterReply, cutAt, plainFrame, serverFrame, wire, withFakeWs, withHost } from './support.js';

const ECHO = 0x0300;
const status = (code: StatusCode) => (error: unknown) => error instanceof NalixStatus && error.code === code;
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function until(condition: () => boolean): Promise<void> {
  for (let i = 0; i < 1000 && !condition(); i++) await sleep(1);
  assert.ok(condition(), `timed out waiting for ${condition}`);
}

const HANDSHAKE = ['-0', '-3']; // SESSION_INIT and SESSION_PROOF; the server key is known already
const RESUME = '-2';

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
      if (state === ConnectivityState.READY) rekey ??= session.rekey(250);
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

for (const when of [ConnectivityState.CONNECTING, ConnectivityState.READY]) {
  test(
    `recovery: connectWithResume() called when an automatic attempt is ${ConnectivityState[when]} shares it`,
    withHost(async (_host, sockets) => {
      const session = await NalixClient.connect(options);
      const calls: Promise<{ resumed: boolean }>[] = [];
      const order: string[] = [];
      session.onStateChange((state) => {
        if (state === when) calls.push(session.connectWithResume(), session.connectWithResume());
      });
      session.onResumed = async () => {
        order.push('resumed');
        // Neither waits for the attempt that waits for this callback, nor resumes again.
        assert.equal((await session.connectWithResume()).resumed, true);
      };
      session.onReady(() => order.push('ready'));

      sockets[0].serverClose(1006, '', false);
      await until(() => order.includes('ready'));
      assert.deepEqual((await Promise.all(calls)).map((r) => r.resumed), [true, true]);
      assert.deepEqual([order, sockets.length, wire(sockets[1])], [['resumed', 'ready'], 2, [RESUME]]);
      await session.disconnect();
    })
  );
}

test(
  'recovery: connectWithResume() that shares a failed attempt can be called again at once',
  withHost(async (_host, sockets) => {
    const session = await NalixClient.connect({ ...options, resumeFallbackToHandshake: false });
    let call: Promise<unknown> | undefined;
    session.onStateChange((state) => {
      if (state !== ConnectivityState.READY || call) return;
      call = session.connectWithResume().catch(() => session.connectWithResume());
    });
    sockets[0].serverClose(1006, '', false);
    await until(() => call !== undefined);
    await call;
    assert.deepEqual([session.isConnected, sockets.map(wire).slice(1)], [true, [[RESUME], [RESUME]]]);
    await session.disconnect();
  }, cutAt(1, ProtocolOpCode.SESSION_SIGNAL))
);

for (const [step, opcode, cut, last] of [
  ['resume', ProtocolOpCode.SESSION_SIGNAL, [RESUME], HANDSHAKE],
  ['handshake', ProtocolOpCode.SESSION_INIT, ['-0'], HANDSHAKE],
] as const) {
  test(
    `recovery: lost during the ${step}, it goes on with the connection a state listener opens`,
    withHost(async (host, sockets) => {
      const session = await NalixClient.connect(options);
      if (step === 'handshake') session.sessionState.sessionToken = 0n; // nothing to resume
      host.resumeReason = ProtocolReason.SESSION_EXPIRED;
      let losses = 0;
      let own: Promise<void> | undefined;
      let ready = false;
      session.onStateChange((state) => {
        if (state === ConnectivityState.TRANSIENT_FAILURE && ++losses === 2) own = session.connect();
      });
      session.onReady(() => (ready = true));

      sockets[0].serverClose(1006, '', false);
      await until(() => ready);
      await own;
      assert.deepEqual(sockets.slice(1).map(wire), [cut, last]);
      assert.deepEqual([losses, session.isEncrypted], [2, true]);
      await session.disconnect();
    }, cutAt(1, opcode))
  );
}

/** Closes these sockets when they are about to carry a packet with this opcode. */
const cutAll = (indexes: number[], opcode: number) => {
  const cuts = indexes.map((index) => cutAt(index, opcode));
  return (socket: FakeWs, sent: number) => cuts.some((cut) => cut(socket, sent));
};

for (const autoReconnect of [false, true]) {
  test(
    `recovery: connectWithResume() of a state listener takes over a lost handshake, autoReconnect ${autoReconnect}`,
    withHost(async (_host, sockets) => {
      const session = new WebSocketSession({ ...options, autoReconnect, reconnectIntervalMs: 60_000 });
      const calls: Promise<unknown>[] = [];
      session.onStateChange((state) => {
        if (state === ConnectivityState.TRANSIENT_FAILURE) calls.push(session.connectWithResume());
      });
      await session.connectWithResume();
      await Promise.all(calls);
      assert.deepEqual([calls.length, sockets.map(wire)], [2, [['-0'], ['-0'], ['-0', '-1', '-3']]]);
      await session.disconnect();
    }, cutAll([0, 1], ProtocolOpCode.SESSION_INIT))
  );
}

test(
  'recovery: lost again and again during the handshake, it goes on with every connection a state listener opens',
  withHost(async (_host, sockets) => {
    const session = await NalixClient.connect(options);
    session.sessionState.sessionToken = 0n; // nothing to resume
    const own: Promise<void>[] = [];
    session.onStateChange((state) => {
      if (state === ConnectivityState.TRANSIENT_FAILURE && sockets.length > 1) own.push(session.connect());
    });
    sockets[0].serverClose(1006, '', false);
    await session.waitUntilReady(2000);
    await Promise.all(own);
    assert.deepEqual(sockets.slice(1).map(wire), [['-0'], ['-0'], HANDSHAKE]);
    await session.disconnect();
  }, cutAll([1, 2], ProtocolOpCode.SESSION_INIT))
);

test(
  'recovery: lost during onResumed, it goes on with the connection of a state listener and runs the callback again',
  withHost(async (_host, sockets) => {
    for (const how of ['connect', 'connectWithResume'] as const) {
      sockets.length = 0;
      const session = await NalixClient.connect(options);
      const own: Promise<unknown>[] = [];
      let logins = 0;
      session.onStateChange((state) => {
        if (state === ConnectivityState.TRANSIENT_FAILURE && sockets.length === 2) own.push(session[how]());
      });
      session.onResumed = async () => {
        logins++;
        await session.request(ECHO, 'login');
      };
      sockets[0].serverClose(1006, '', false);
      await session.waitUntilReady(2000);
      await Promise.all(own);
      assert.deepEqual([own.length, logins, sockets.slice(1).map(wire)], [1, 2, [[RESUME, '300'], [RESUME, '300']]]);
      await session.disconnect();
    }
  }, cutAt(1, ECHO))
);

test(
  'recovery: connectWithResume() inside onResumed connects again when the connection is lost meanwhile',
  withHost(async (_host, sockets) => {
    const session = await NalixClient.connect(options);
    session.onResumed = async () => {
      await session.request(ECHO, 'login').catch(async () => {
        await session.connectWithResume();
        assert.equal(session.isConnected, true);
      });
    };
    sockets[0].serverClose(1006, '', false);
    await session.waitUntilReady(2000);
    assert.deepEqual([session.isConnected, sockets.length], [true, 3]);
    await session.disconnect();
  }, cutAt(1, ECHO))
);

test(
  'recovery: without resumeOnReconnect, calls of the application still share its connectWithResume()',
  withHost(async (_host, sockets) => {
    const session = await NalixClient.connect({ ...options, resumeOnReconnect: false });
    const calls: Promise<{ resumed: boolean }>[] = [];
    session.onStateChange((state) => {
      if (state === ConnectivityState.READY) calls.push(session.connectWithResume());
    });
    const encryptedWhenReady: boolean[] = [];
    session.onReady(() => encryptedWhenReady.push(wire(sockets[1]).length === 1));
    sockets[0].serverClose(1006, '', false);
    await until(() => calls.length === 1);
    await sleep(0); // the attempt is over, the resume is not
    calls.push(session.connectWithResume());
    await session.waitUntilReady(2000);
    assert.deepEqual((await Promise.all(calls)).map((r) => r.resumed), [true, true]);
    assert.deepEqual([wire(sockets[1]), encryptedWhenReady], [[RESUME], [true]]);
    await session.disconnect();
  })
);

for (const [ends, end, code] of [
  ['is lost', (socket: FakeWs) => socket.serverClose(1001, 'bye'), StatusCode.UNAVAILABLE],
  ['is closed', (_socket: FakeWs, session: WebSocketSession) => session.close(), StatusCode.CANCELLED],
] as const) {
  test(
    `handshake: its proof of work stops when the connection ${ends}, and nothing of it goes out on the next one`,
    withHost(async (host, sockets) => {
      host.powDifficulty = 60; // takes years
      const session = new WebSocketSession({ url: options.url, connectTimeoutMs: 5000 });
      const handshake = assert.rejects(session.connectWithResume(), status(code));
      await until(() => sockets[0]?.sent.length === 2);
      await sleep(20); // the puzzle has arrived

      host.powDifficulty = 0;
      const start = performance.now();
      end(sockets[0], session);
      await handshake;
      assert.ok(performance.now() - start < 2000, 'not at the timeout of the handshake');
      await session.connectWithResume();
      assert.deepEqual(wire(sockets[1]), ['-0', '-1', '-3']);
      await session.disconnect();
    })
  );
}

// ---- The first authentication ----------------------------------------------------------------------------------------

const FIRST_HANDSHAKE = ['-0', '-1', '-3']; // it also asks for the key of the server

test(
  'connectWithResume: until it has authenticated the connection, packets wait or are refused',
  withHost(async (_host, sockets) => {
    const session = new WebSocketSession({ url: options.url });
    const waiting: Promise<unknown>[] = [];
    const untilReady = () => session.waitUntilReady(2000).then(() => assert.equal(session.isEncrypted, true));
    session.onStateChange((state) => {
      if (state !== ConnectivityState.READY) return;
      waiting.push(session.request(ECHO, 'secret'), untilReady());
      waiting.push(session.stream(Packet.create(0x0301, 'secret'), 0x0301, { isEnd: () => true }).next());
      assert.throws(() => session.send(ECHO, 'secret'), status(StatusCode.UNAVAILABLE));
    });
    const connecting = session.connectWithResume();
    waiting.push(session.request(ECHO, 'made before it was connected'), untilReady());
    await connecting;
    await Promise.all(waiting);
    assert.deepEqual(wire(sockets[0]), [...FIRST_HANDSHAKE, '300', '300', '301']);
    await session.disconnect();
  })
);

test(
  'connectWithResume: when it fails, nothing is sent until it succeeds',
  withHost(async (host, sockets) => {
    const session = new WebSocketSession({ url: options.url });
    const refused = status(StatusCode.UNAVAILABLE);
    host.forgeFinishProof = true;
    const connecting = assert.rejects(session.connectWithResume(), status(StatusCode.UNAUTHENTICATED));
    await assert.rejects(session.request(ECHO, 'secret', { timeoutMs: 0 }), refused);
    await connecting;
    await assert.rejects(session.request(ECHO, 'secret'), refused);
    assert.throws(() => session.send(ECHO, 'secret'), refused);
    assert.deepEqual([session.isConnected, wire(sockets[0])], [true, FIRST_HANDSHAKE]);

    host.forgeFinishProof = false;
    await session.connectWithResume();
    await session.request(ECHO, 'secret');
    assert.deepEqual([sockets.length, wire(sockets[0]).at(-1)], [1, '300']);
    await session.disconnect();
  })
);

test(
  'connectWithResume: given up or closed, it tells the requests that wait for it',
  withHost(async () => {
    for (const giveUp of ['abort', 'disconnect']) {
      const session = new WebSocketSession({ url: options.url });
      const controller = new AbortController();
      const { signal } = controller;
      const connecting = assert.rejects(session.connectWithResume({ signal }), status(StatusCode.CANCELLED));
      const code = giveUp === 'abort' ? StatusCode.UNAVAILABLE : StatusCode.CANCELLED;
      const waiting = assert.rejects(session.request(ECHO, null, { timeoutMs: 0 }), status(code));
      if (giveUp === 'abort') controller.abort();
      else session.close();
      await Promise.all([connecting, waiting]);
    }
  })
);

test(
  'connectWithResume: when the server is down at first, auto-reconnect authenticates the session once it is up',
  withHost(async (_host, sockets) => {
    const session = new WebSocketSession(options);
    const encryptedWhenReady: boolean[] = [];
    session.onReady(() => encryptedWhenReady.push(session.isEncrypted));
    const connecting = assert.rejects(session.connectWithResume(), status(StatusCode.UNAVAILABLE));
    sockets[0].onopen = null;
    sockets[0].serverClose(1006, '', false);
    await connecting;
    await session.request(ECHO, 'secret');
    assert.deepEqual([wire(sockets[1]), encryptedWhenReady], [[...FIRST_HANDSHAKE, '300'], [true]]);
    await session.disconnect();
  })
);

test(
  'connectWithResume: on an authenticated connection it does nothing, because the server would end it',
  withHost(async (host, sockets) => {
    const session = await NalixClient.connect({ url: options.url });
    host.resumeReason = ProtocolReason.STATE_VIOLATION;
    const reply = session.request(ECHO);
    assert.deepEqual(await session.connectWithResume(), { resumed: true, reason: ProtocolReason.NONE });
    await reply;
    assert.deepEqual(sockets.map(wire), [[...FIRST_HANDSHAKE, '300']]);
    await session.disconnect();
  })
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

test('connect: while the server is closing the connection, the old one ends first', withFakeWs(async () => {
  const session = new WebSocketSession({ url: 'ws://fake' });
  const events: unknown[] = [];
  session.onStateChange((state) => events.push(state));
  session.onDisconnected((reason) => events.push(reason.code));
  await session.connect();
  const lost = assert.rejects(session.request(ECHO, null, { timeoutMs: 1000 }), status(StatusCode.UNAVAILABLE));
  FakeWs.all[0].readyState = FakeWs.CLOSING; // its close frame has arrived, the close event has not

  await session.connect();
  FakeWs.all[0].serverClose(1000, '');
  await lost;
  const { CONNECTING, READY, TRANSIENT_FAILURE } = ConnectivityState;
  assert.deepEqual(events, [CONNECTING, READY, TRANSIENT_FAILURE, StatusCode.UNAVAILABLE, CONNECTING, READY]);
  assert.equal(session.isConnected, true);
  await session.disconnect();
}));

for (const [step, reply, reason] of [
  ['a handshake', ProtocolOpCode.SESSION_ESTABLISHED, ProtocolReason.NONE],
  ['a resume', ProtocolOpCode.SESSION_SIGNAL, ProtocolReason.NONE],
  ['a rejected resume', ProtocolOpCode.SESSION_SIGNAL, ProtocolReason.SESSION_EXPIRED],
] as const) {
  test(
    `disconnect: at any moment after ${step}, the session stays closed`,
    withHost(async (host, sockets) => {
      for (let microtasks = 0; microtasks < 24; microtasks++) {
        host.resumeReason = ProtocolReason.NONE;
        const session = new WebSocketSession(options);
        if (reply === ProtocolOpCode.SESSION_SIGNAL) {
          await session.connectWithResume();
          await session.disconnect();
          host.resumeReason = reason;
        }
        await session.connect();
        const connectedWhenReady: boolean[] = [];
        session.onReady(() => connectedWhenReady.push(session.isConnected));
        let opened = 0;
        afterReply(sockets.at(-1)!, reply, microtasks, () => {
          session.close();
          opened = sockets.length;
        });
        await session.connectWithResume().catch(() => {});
        await until(() => opened > 0);
        await sleep(3);
        const states = [session.state, sockets.length, connectedWhenReady.includes(false)];
        assert.deepEqual(states, [ConnectivityState.SHUTDOWN, opened, false], `after ${microtasks} microtasks`);
      }
    })
  );
}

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
