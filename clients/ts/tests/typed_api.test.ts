/** Packet classes, streams, channels and cancellation. */
import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  ControlType,
  NalixStatus,
  Packet,
  PacketHeader,
  ProtocolAdvice,
  ProtocolOpCode,
  ProtocolReason,
  StatusCode,
  WebSocketSession,
} from '../src/index.js';
import { FakeWs, WireSession, plainFrame, tick, withFakeWs } from './support.js';

/** Written like the classes NxProto generates: the header starts empty. */
abstract class Item {
  public header: PacketHeader = new PacketHeader();
  constructor(
    public value: number = 0,
    public isEndOfStream: boolean = false
  ) {}
  public encode(): Uint8Array {
    return new Packet(this.header, new Uint8Array([this.value, this.isEndOfStream ? 1 : 0])).encode();
  }
  protected static read<T extends Item>(type: new () => T, raw: Uint8Array | ArrayBuffer): T {
    const packet = Packet.decode(raw);
    if (packet.payload.length < 2) {
      throw new RangeError('buffer too small');
    }
    const item = new type();
    item.header = packet.header;
    item.value = packet.payload[0];
    item.isEndOfStream = packet.payload[1] === 1;
    return item;
  }
}
class Query extends Item {
  public static readonly OPCODE: number = 0x0300;
  public static decode = (raw: Uint8Array | ArrayBuffer): Query => Item.read(Query, raw);
}
class Row extends Item {
  public static readonly OPCODE: number = 0x0301;
  public static decode = (raw: Uint8Array | ArrayBuffer): Row => Item.read(Row, raw);
}
class Note extends Item {
  public static readonly OPCODE: number = 0x0302;
  public static decode = (raw: Uint8Array | ArrayBuffer): Note => Item.read(Note, raw);
}

const status = (code: StatusCode) => (err: unknown) => err instanceof NalixStatus && err.code === code;
const item = (type: { OPCODE: number }, value: number, last: boolean, seq = 0) =>
  plainFrame(type.OPCODE, new Uint8Array([value, last ? 1 : 0]), seq);
const values = (items: Item[]) => items.map((i) => i.value);

async function collect<T>(items: AsyncIterable<T>): Promise<T[]> {
  const all: T[] = [];
  for await (const i of items) all.push(i);
  return all;
}

function refusal(opcode: number, seq: number): Uint8Array {
  const p = new Uint8Array(15);
  const view = new DataView(p.buffer);
  p[0] = ControlType.FAIL;
  view.setUint16(1, ProtocolReason.FORBIDDEN, true);
  p[3] = ProtocolAdvice.DO_NOT_RETRY;
  view.setUint32(5, opcode, true);
  return plainFrame(ProtocolOpCode.SYSTEM_DIRECTIVE, p, seq);
}

test('a typed request returns the reply class and ignores other packets with its sequence ID', async () => {
  const session = new WireSession();
  const query = new Query(5);
  const reply = session.request(query, Row);
  await tick();
  const sent = session.lastSent();
  assert.equal(sent.opcode, Query.OPCODE);
  assert.notEqual(sent.sequenceId, 0);
  assert.equal(query.header.sequenceId, 0, 'the message can be sent again');
  session.receive(item(Note, 1, false, sent.sequenceId));
  session.receive(item(Row, 2, false, sent.sequenceId + 1));
  session.receive(item(Row, 3, false, sent.sequenceId));
  const row: Row = await reply;
  assert.ok(row instanceof Row);
  assert.equal(row.value, 3);

  session.send(new Query(7));
  assert.deepEqual([session.lastSent().opcode, session.lastSent().payload[0]], [Query.OPCODE, 7]);
  await assert.rejects(session.request(query as never), status(StatusCode.INVALID_ARGUMENT));
});

test('tryRequest reports failures as values', async () => {
  const session = new WireSession();
  const answer = async (frame: (seq: number) => Uint8Array) => {
    const outcome = session.tryRequest(new Query(), Row, { timeoutMs: 1000 });
    await tick();
    session.receive(frame(session.lastSent().sequenceId));
    return outcome;
  };
  const good = await answer((seq) => item(Row, 4, false, seq));
  assert.ok(good.ok && good.value.value === 4);
  const refused = await answer((seq) => refusal(Query.OPCODE, seq));
  assert.ok(!refused.ok && refused.kind === 'rejected' && refused.error.details?.reason === ProtocolReason.FORBIDDEN);
  const malformed = await answer((seq) => plainFrame(Row.OPCODE, new Uint8Array(1), seq));
  assert.ok(!malformed.ok && malformed.kind === 'failed' && malformed.error.code === StatusCode.DATA_LOSS);
  assert.equal((await session.tryRequest(new Query(), Row, { timeoutMs: 5 })).kind, 'timeout');
  session.close();
  assert.equal((await session.tryRequest(new Query(), Row)).kind, 'unavailable');
});

test('a request can be aborted while it waits for the reply or for a retry', async () => {
  const session = new WireSession();
  for (const wait of [1, 30]) {
    const abort = new AbortController();
    const options = { signal: abort.signal, timeoutMs: 10, retryCount: 3, retryDelayMs: 5000 };
    const reply = session.request(new Query(), Row, options);
    setTimeout(() => abort.abort(), wait);
    await assert.rejects(reply, status(StatusCode.CANCELLED));
  }
  const before = session.sent.length;
  await assert.rejects(session.request(1, 'x', { signal: AbortSignal.abort() }), status(StatusCode.CANCELLED));
  assert.equal(session.sent.length, before);
});

test('on and once take packet classes', async () => {
  const session = new WireSession();
  const seen: number[] = [];
  const first: number[] = [];
  const errors: StatusCode[] = [];
  session.onError((e) => errors.push(e.code));
  const sub = session.on(Row, (row) => seen.push(row.value));
  session.once(Row, (row) => first.push(row.value));
  session.receive(item(Row, 1, false));
  session.receive(plainFrame(Row.OPCODE, new Uint8Array(0)));
  session.receive(item(Row, 2, false));
  sub.unsubscribe();
  session.receive(item(Row, 3, false));
  assert.deepEqual([seen, first, errors], [[1, 2], [1], [StatusCode.DATA_LOSS]]);
});

test('a stream yields its items up to the last one and leaves everything else alone', async () => {
  const session = new WireSession();
  const pushed: number[] = [];
  session.on(Row, (row) => pushed.push(row.value));
  const rows = collect(session.stream(new Query(), Row));
  await tick();
  const seq = session.lastSent().sequenceId;
  session.receive(item(Row, 1, false, seq));
  session.receive(item(Row, 90, true, seq + 1));
  session.receive(item(Row, 2, false, seq));
  session.receive(item(Row, 3, true, seq));
  const typed: Row[] = await rows;
  assert.deepEqual(values(typed), [1, 2, 3]);
  session.receive(item(Row, 91, false, seq)); // the stream is over
  assert.deepEqual(pushed, [90, 91]);

  const raw = collect(session.stream(Packet.create(Query.OPCODE), Row.OPCODE, { isEnd: (p) => p.payload[0] === 1 }));
  await tick();
  session.receive(item(Row, 1, false, session.lastSent().sequenceId));
  assert.equal((await raw)[0].opcode, Row.OPCODE);

  const endless = collect(session.stream(Packet.create(Query.OPCODE), Row.OPCODE));
  await tick();
  session.receive(item(Row, 1, false, session.lastSent().sequenceId));
  await assert.rejects(endless, status(StatusCode.INVALID_ARGUMENT));
});

test('leaving a stream early removes it', async () => {
  const session = new WireSession();
  const pushed: number[] = [];
  session.on(Row, (row) => pushed.push(row.value));
  setTimeout(() => {
    const seq = session.lastSent().sequenceId;
    [1, 2].forEach((v) => session.receive(item(Row, v, false, seq)));
    setTimeout(() => session.receive(item(Row, 3, true, seq)), 5);
  }, 1);
  for await (const row of session.stream(new Query(), Row)) {
    assert.equal(row.value, 1);
    break;
  }
  await new Promise((r) => setTimeout(r, 10));
  assert.deepEqual(pushed, [3]);
});

test('a stream fails with the reason', async () => {
  const session = new WireSession();
  const failing = async (cause: (seq: number) => void, options = {}) => {
    const rows = collect(session.stream(new Query(), Row, options));
    rows.catch(() => {});
    await tick();
    cause(session.lastSent().sequenceId);
    return rows;
  };
  await assert.rejects(failing((seq) => session.receive(refusal(Query.OPCODE, seq))), status(StatusCode.PERMISSION_DENIED));
  await assert.rejects(failing((seq) => session.receive(plainFrame(Row.OPCODE, new Uint8Array(1), seq))), status(StatusCode.DATA_LOSS));
  await assert.rejects(failing(() => {}, { inactivityTimeoutMs: 5 }), status(StatusCode.DEADLINE_EXCEEDED));
  const abort = new AbortController();
  await assert.rejects(failing(() => abort.abort(), { signal: abort.signal }), status(StatusCode.CANCELLED));
  session.failNextSend = true;
  await assert.rejects(collect(session.stream(new Query(), Row)), status(StatusCode.UNAVAILABLE));
});

test('the time a reader takes does not count as inactivity', async () => {
  const session = new WireSession();
  setTimeout(() => {
    const seq = session.lastSent().sequenceId;
    session.receive(item(Row, 1, false, seq));
    setTimeout(() => session.receive(item(Row, 2, true, seq)), 60);
  }, 1);
  const seen: number[] = [];
  for await (const row of session.stream(new Query(), Row, { inactivityTimeoutMs: 40 })) {
    seen.push(row.value);
    await new Promise((r) => setTimeout(r, 50));
  }
  assert.deepEqual(seen, [1, 2]);
});

test('collectStream repeats a stream that stalled, and only that', async () => {
  const session = new WireSession();
  const rows = session.collectStream(new Query(), Row, { timeoutMs: 50 });
  await tick();
  const first = session.lastSent().sequenceId;
  session.receive(item(Row, 1, false, first));
  while (session.sent.length < 2) await tick();
  const second = session.lastSent().sequenceId;
  assert.notEqual(second, first);
  session.receive(item(Row, 9, true, first)); // late: belongs to the abandoned attempt
  session.receive(item(Row, 1, false, second));
  session.receive(item(Row, 2, true, second));
  assert.deepEqual(values(await rows), [1, 2]);
  assert.equal(session.sent.length, 2);

  await assert.rejects(session.collectStream(new Query(), Row, { timeoutMs: 5 }), status(StatusCode.DEADLINE_EXCEEDED));
  assert.equal(session.sent.length, 4);
  const refused = session.collectStream(new Query(), Row);
  await tick();
  session.receive(refusal(Query.OPCODE, session.lastSent().sequenceId));
  await assert.rejects(refused, status(StatusCode.PERMISSION_DENIED));
  assert.equal(session.sent.length, 5);
});

test('a terminator ends a stream without being an item of what is collected', async () => {
  class Entry extends Item {
    public static readonly OPCODE: number = Row.OPCODE;
    public isTerminator: boolean = false;
    public static decode = (raw: Uint8Array | ArrayBuffer): Entry => {
      const entry = Item.read(Entry, raw);
      entry.isTerminator = Packet.decode(raw).payload[2] === 1;
      return entry;
    };
  }
  const session = new WireSession();
  const entry = (value: number, last: boolean, terminator: boolean) =>
    session.receive(plainFrame(Entry.OPCODE, new Uint8Array([value, Number(last), Number(terminator)]), session.lastSent().sequenceId));

  const empty = session.collectStream(new Query(), Entry);
  await tick();
  entry(0, true, true);
  assert.deepEqual(await empty, []);

  const some = session.collectStream(new Query(), Entry);
  await tick();
  entry(1, false, true); // only the end mark can be a terminator
  entry(2, false, false);
  entry(0, true, true);
  assert.deepEqual(values(await some), [1, 2]);

  const data = session.collectStream(new Query(), Entry);
  await tick();
  entry(3, true, false);
  assert.deepEqual(values(await data), [3]);

  const composite = session.requestWithStreams(new Query(), Query, [Entry]);
  await tick();
  entry(4, false, false);
  entry(0, true, true);
  session.receive(item(Query, 9, false, session.lastSent().sequenceId));
  assert.deepEqual(values((await composite).items[0]), [4]);

  const streamed = collect(session.stream(new Query(), Entry));
  await tick();
  entry(5, false, false);
  entry(0, true, true);
  assert.deepEqual(values(await streamed), [5, 0]);
});

test('requestWithStreams gathers a header and several streams in any order', async () => {
  const session = new WireSession();
  const reply = session.requestWithStreams(new Query(), Query, [Row, Note]);
  await tick();
  const seq = session.lastSent().sequenceId;
  session.receive(item(Note, 1, true, seq));
  session.receive(item(Query, 7, false, seq));
  session.receive(item(Row, 2, false, seq));
  session.receive(item(Row, 3, true, seq));
  const { header, items } = await reply;
  const [rows, notes]: [Row[], Note[]] = items;
  assert.equal(header.value, 7);
  assert.deepEqual([values(rows), values(notes)], [[2, 3], [1]]);

  const stalled = session.requestWithStreams(new Query(), Query, [Row], { timeoutMs: 10 });
  await tick();
  session.receive(item(Query, 7, false, session.lastSent().sequenceId));
  await assert.rejects(stalled, status(StatusCode.DEADLINE_EXCEEDED));
});

test('a channel queues pushes, drops the oldest when full and skips malformed packets', async () => {
  const session = new WireSession();
  const errors: StatusCode[] = [];
  session.onError((e) => errors.push(e.code));
  const bounded = session.channel(Row, { capacity: 2 });
  const raw = session.channel(Row.OPCODE);
  [1, 2, 3].forEach((v) => session.receive(item(Row, v, false)));
  session.receive(plainFrame(Row.OPCODE, new Uint8Array(1)));
  assert.equal(bounded.tryReceive()?.value, 2);
  assert.equal((await bounded.receive()).value, 3);
  assert.equal(bounded.tryReceive(), undefined);
  assert.equal(errors.length, 1);
  assert.equal((await raw.receive()).payload[0], 1);
  await assert.rejects(bounded.receive({ timeoutMs: 5 }), status(StatusCode.DEADLINE_EXCEEDED));
  const impatient = new AbortController();
  setTimeout(() => impatient.abort(), 5);
  await assert.rejects(bounded.receive({ signal: impatient.signal }), status(StatusCode.CANCELLED));
  session.receive(item(Row, 4, false)); // a reader that gave up must not swallow it
  assert.equal(bounded.tryReceive()?.value, 4);

  setTimeout(() => bounded.close(), 5);
  assert.deepEqual(await collect(bounded), []);
  await assert.rejects(bounded.receive(), status(StatusCode.CANCELLED));
  const abort = new AbortController();
  setTimeout(() => abort.abort(), 5);
  await assert.rejects(collect(session.channel(Row, { signal: abort.signal })), status(StatusCode.CANCELLED));
  assert.throws(() => session.channel(Row, { capacity: 0 }), status(StatusCode.INVALID_ARGUMENT));
});

test('waitFor returns the first push that matches', async () => {
  const session = new WireSession();
  const row = session.waitFor(Row, (r) => r.value > 1, { timeoutMs: 1000 });
  [1, 2, 3].forEach((v) => session.receive(item(Row, v, false)));
  assert.equal((await row).value, 2);
  await assert.rejects(session.waitFor(Row, undefined, { timeoutMs: 5 }), status(StatusCode.DEADLINE_EXCEEDED));
  session.close();
  await assert.rejects(session.waitFor(Row), status(StatusCode.UNAVAILABLE));
});

test('a connection that ends takes streams and channels with it and is announced once', withFakeWs(async () => {
  const session = new WebSocketSession('ws://fake/ws');
  const ends: StatusCode[] = [];
  session.onDisconnected((reason) => ends.push(reason.code));
  await session.disconnect(); // was not connected
  for (const [end, code] of [
    [() => FakeWs.all.at(-1)!.serverClose(1001, 'bye'), StatusCode.UNAVAILABLE],
    [() => void session.disconnect(), StatusCode.CANCELLED],
  ] as const) {
    await session.connect();
    const waiting = [
      collect(session.stream(new Query(), Row)),
      collect(session.channel(Row)),
      session.waitFor(Row),
    ].map((p) => assert.rejects(p as Promise<unknown>, status(code)));
    await tick();
    end();
    await Promise.all(waiting);
  }
  assert.deepEqual(ends, [StatusCode.UNAVAILABLE, StatusCode.CANCELLED]);
}));
