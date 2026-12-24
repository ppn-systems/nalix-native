/** Requests that meet odd replies, sizes and time limits, and JSON payloads. */
import { mock, test } from 'node:test';
import assert from 'node:assert/strict';
import { NalixStatus, Packet, PacketFlags, ProtocolOpCode, ControlType, StatusCode } from '../src/index.js';
import { WebSocketConnection } from '../src/sdk/transport/internal/ws/websocket-connection.js';
import { startTimer } from '../src/sdk/transport/internal/timer.js';
import { HostedSession, WireSession, plainFrame, withFakeWs } from './support.js';

const status = (code: StatusCode) => (error: unknown) => error instanceof NalixStatus && error.code === code;
const PENDING = Symbol('pending');
const settled = <T>(work: Promise<T>, ms = 20) =>
  Promise.race([work, new Promise<typeof PENDING>((resolve) => setTimeout(resolve, ms, PENDING))]);

test('request: a predicate that throws fails its own request only', async () => {
  const session = new WireSession();
  const owner = session.request(0x0300, null, { predicate: (p) => p.json().id === 5 });
  const refused = new NalixStatus(StatusCode.PERMISSION_DENIED, 'mine');
  const typed = session.request(0x0302, null, {
    predicate: () => {
      throw refused;
    },
  });
  const other = session.request(0x0301, null, { sequenceId: 77 });
  owner.catch(() => {});
  typed.catch(() => {});
  session.receive(plainFrame(0x0301, new Uint8Array([0xff, 1]), 77));
  assert.deepEqual([...(await other).payload], [0xff, 1]);
  await assert.rejects(owner, status(StatusCode.INTERNAL));
  await assert.rejects(typed, refused);
});

test('request: replies up to 1 MiB arrive by default', async () => {
  const session = new WireSession();
  assert.equal(session.config.maxMessageSize, 1_048_576);
  const request = session.request(0x0300, null, { sequenceId: 9 });
  session.receive(plainFrame(0x0300, new Uint8Array(70_000), 9));
  assert.equal((await request).payload.length, 70_000);
});

test('request: a reply above the limit fails its request at once', async () => {
  const session = new WireSession({ maxMessageSize: 1024 });
  const request = session.request(0x0300, null, { sequenceId: 9 });
  session.receive(plainFrame(0x0300, new Uint8Array(1024), 9));
  await assert.rejects(request, status(StatusCode.RESOURCE_EXHAUSTED));
});

test('time: 0 and Infinity are no limit, and a long one is not cut short', async () => {
  const session = new WireSession();
  for (const timeoutMs of [0, Infinity, 2 ** 31]) {
    const request = session.request(0x0300, null, { timeoutMs });
    assert.equal(await settled(request), PENDING, String(timeoutMs));
    session.receive(plainFrame(0x0300, new Uint8Array([1]), session.lastSent().sequenceId));
    assert.equal((await request).payload[0], 1);
  }
  const byDefault = new WireSession({ requestTimeoutMs: 0 }).request(0x0300);
  assert.equal(await settled(byDefault), PENDING);
  await assert.rejects(session.request(0x0300, null, { timeoutMs: 0, deadlineMs: 20 }), status(StatusCode.DEADLINE_EXCEEDED));
  const channel = session.channel(0x0400);
  assert.equal(await settled(channel.receive({ timeoutMs: Infinity })), PENDING);
  assert.equal(await settled(channel.receive({ timeoutMs: 2 ** 31 })), PENDING);
  channel.close();
});

test('time: a connection attempt without a limit waits', withFakeWs(async () => {
  for (const timeoutMs of [0, Infinity]) {
    const connection = new WebSocketConnection('ws://fake', undefined, { onMessage() {}, onClosed() {} });
    await connection.open(timeoutMs);
    assert.equal(connection.isOpen, true);
  }
  const session = new HostedSession({ connectTimeoutMs: 0 });
  await session.handshake();
  assert.equal(session.isEncrypted, true);
}));

test('timer: a delay beyond the limit of JavaScript timers is waited for in steps', () => {
  mock.timers.enable({ apis: ['setTimeout'] });
  try {
    let fired = 0;
    const max = 2 ** 31 - 1;
    startTimer(max + 1000, () => fired++);
    const cancel = startTimer(max + 1000, () => (fired += 100));
    mock.timers.tick(max);
    cancel();
    mock.timers.tick(999);
    assert.equal(fired, 0);
    mock.timers.tick(1);
    assert.equal(fired, 1);
  } finally {
    mock.timers.reset();
  }
});

/** A SYSTEM_TIMESYNC reply. */
function timeSync(type: ControlType, sequenceId: number, unixMs: number): Uint8Array {
  const payload = new Uint8Array(17);
  payload[0] = type;
  new DataView(payload.buffer).setBigInt64(1, BigInt(unixMs), true);
  return plainFrame(ProtocolOpCode.SYSTEM_TIMESYNC, payload, sequenceId);
}

test('time: a late reply to an earlier syncTime() or ping() does not answer the next one', async () => {
  const session = new WireSession();
  await assert.rejects(session.syncTime(5), status(StatusCode.DEADLINE_EXCEEDED));
  const late = session.lastSent().sequenceId;
  const sync = session.syncTime(1000);
  session.receive(timeSync(ControlType.TIMESYNCRESPONSE, late, Date.now() - 5000));
  assert.equal(await settled(sync, 5), PENDING);
  session.receive(timeSync(ControlType.TIMESYNCRESPONSE, session.lastSent().sequenceId, Date.now()));
  assert.ok(Math.abs((await sync).offsetMs) < 1000);

  const first = session.ping(1000);
  const second = session.ping(1000);
  session.receive(timeSync(ControlType.PONG, session.lastSent().sequenceId, 1));
  await second;
  assert.equal(await settled(first, 5), PENDING);
  session.receive(timeSync(ControlType.PONG, session.lastSent().sequenceId - 1, 1));
  await first;
});

test('json: every value arrives as JSON, in sendJson and requestJson', async () => {
  const session = new WireSession();
  for (const value of [42, 0, true, false, 'hi', '', null, [1], { a: 1 }]) {
    session.sendJson(0x0300, value);
    assert.deepEqual(session.lastSent().json(), value);
    const request = session.requestJson(0x0300, value);
    assert.deepEqual(session.lastSent().json(), value);
    session.receive(plainFrame(0x0300, session.lastSent().payload, session.lastSent().sequenceId));
    assert.deepEqual(await request, value);
  }
  session.sendJson(0x0300, undefined);
  assert.equal(session.lastSent().payload.length, 0);
});

test('json: the options of the packet are kept', () => {
  const session = new WireSession();
  session.setSecret(new Uint8Array(32).fill(1));
  session.sendJson(0x0300, 1, { encrypt: false, flags: PacketFlags.SYSTEM, priority: 3, sequenceId: 9 });
  const { flags, priority, sequenceId } = session.lastSent();
  assert.deepEqual([flags, priority, sequenceId], [PacketFlags.SYSTEM, 3, 9]);
  session.requestJson(0x0300, 1, { encrypt: false, flags: PacketFlags.SYSTEM, priority: 2, sequenceId: 10 }).catch(() => {});
  const sent = session.lastSent();
  assert.deepEqual([sent.flags, sent.priority, sent.sequenceId], [PacketFlags.SYSTEM, 2, 10]);
  session.receive(plainFrame(0x0300, new Uint8Array(), 10));
});

test('json: a payload that is no JSON is DATA_LOSS for the request and for onError', async () => {
  const session = new WireSession();
  const errors: StatusCode[] = [];
  let calls = 0;
  session.onError((error) => errors.push(error.code));
  session.onJson(0x0400, () => {
    calls++;
    throw new Error('of the application');
  });
  session.receive(plainFrame(0x0400, new TextEncoder().encode('{bad')));
  assert.deepEqual([calls, errors], [0, [StatusCode.DATA_LOSS]]);
  session.receive(plainFrame(0x0400, new TextEncoder().encode('{}')));
  assert.deepEqual([calls, errors.length], [1, 1]);

  const request = session.requestJson(0x0300, {}, { sequenceId: 5 });
  session.receive(plainFrame(0x0300, new TextEncoder().encode('{bad'), 5));
  await assert.rejects(request, status(StatusCode.DATA_LOSS));
});

test('packet: views are sent as their bytes, and values without bytes are refused', () => {
  const buffer = new Uint8Array([0, 1, 2, 3, 4, 5, 6, 7]).buffer;
  assert.deepEqual([...Packet.create(1, new Float32Array([1.5])).payload], [0, 0, 0xc0, 0x3f]);
  assert.deepEqual([...Packet.create(1, new DataView(buffer, 2, 3)).payload], [2, 3, 4]);
  for (const value of [0, 42, true, false, 1n]) {
    assert.throws(() => Packet.create(1, value as any), status(StatusCode.INVALID_ARGUMENT));
  }
});
