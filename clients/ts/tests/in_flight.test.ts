/** Many requests, streams and items at once: each still gets its own, at a cost that does not grow with their number. */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { NalixStatus, Packet, PacketHeader, PendingRequestManager, StatusCode } from '../src/index.js';
import { AsyncQueue } from '../src/sdk/transport/internal/async-queue.js';
import { PacketRoute, PacketRoutes } from '../src/sdk/transport/internal/packet-routes.js';

const packet = (opcode: number, sequenceId: number) => new Packet(new PacketHeader(opcode, 0, 0, sequenceId));
const gone = new NalixStatus(StatusCode.UNAVAILABLE, 'gone');

/** A packet that counts how often its header is looked at. */
function watched(opcode: number, sequenceId: number): { packet: Packet; looks: () => number } {
  let looks = 0;
  const inner = packet(opcode, sequenceId);
  const spy = new Packet(new Proxy(inner.header, { get: (target, name) => (looks++, Reflect.get(target, name)) }));
  return { packet: spy, looks: () => looks };
}

test('in flight: a reply finds its request without asking the others', async () => {
  const table = new PendingRequestManager();
  const replies = Array.from({ length: 2000 }, (_, i) => table.register(i + 1, 0x0200, 0));
  for (const sequenceId of [2000, 1, 1000]) {
    const reply = watched(0x0200, sequenceId);
    assert.equal(table.tryResolve(reply.packet), true);
    assert.equal(await replies[sequenceId - 1], reply.packet);
    assert.ok(reply.looks() < 10, `${reply.looks()} looks at the header`);
  }
  assert.equal(table.tryResolve(packet(0x0200, 1)), false);
  assert.equal(table.count, 1997);
  table.drain(gone);
  const rest = await Promise.allSettled(replies);
  assert.deepEqual([rest.filter((r) => r.status === 'rejected').length, table.count], [1997, 0]);
});

test('in flight: the request registered first gets the packet, with a predicate or without', async () => {
  const table = new PendingRequestManager();
  const order: string[] = [];
  const add = (name: string, predicate?: (p: Packet) => boolean, replyOpcode?: number) =>
    table.register(5, 0x0200, 0, predicate, undefined, replyOpcode).then(
      () => order.push(name),
      (error: NalixStatus) => order.push(`${name}: ${StatusCode[error.code]}`)
    );
  const all = [add('typed', undefined, 0x0300), add('plain'), add('any', () => true), add('later')];
  assert.equal(table.count, 4);
  for (let i = 0; i < 3; i++) assert.equal(table.tryResolve(packet(0x0200, 5)), true);
  assert.equal(table.tryResolve(packet(0x0200, 5)), false); // of the wrong opcode for the first
  assert.equal(table.tryResolve(packet(0x0300, 5)), true);
  await Promise.all(all);
  assert.deepEqual(order, ['plain', 'any', 'later', 'typed']);

  const refused = [add('a'), add('b', () => false), add('c')];
  assert.equal(table.rejectFor(5, 0x0999, gone), false);
  assert.equal(table.rejectFor(5, 0x0200, gone), true);
  table.drain(gone);
  await Promise.all(refused);
  assert.deepEqual(order.slice(4), ['a: UNAVAILABLE', 'b: UNAVAILABLE', 'c: UNAVAILABLE']);
  assert.equal(table.count, 0);
});

test('in flight: a packet is offered to the streams of its request only', () => {
  const routes = new PacketRoutes();
  let offers = 0;
  const ended: number[] = [];
  const stream = (sequenceId: number, opcode = 0x0300): PacketRoute => ({
    request: { sequenceId, opcode: 0x0200 },
    accept: (p) => (offers++, p.opcode === opcode),
    end: () => void ended.push(sequenceId),
  });
  for (let i = 1; i <= 500; i++) routes.add(stream(i));
  const removeSecond = routes.add(stream(7, 0x0400));
  let heard = 0;
  const removeListener = routes.add({ accept: () => (heard++, true), end: () => void ended.push(-1) });

  const push = watched(0x0300, 400);
  assert.equal(routes.deliver(push.packet), true);
  assert.deepEqual([offers, heard, push.looks() < 10], [1, 0, true]);
  assert.equal(routes.deliver(packet(0x0400, 7)), true); // the second of that request
  removeSecond();
  assert.equal(routes.deliver(packet(0x0400, 7)), false);
  assert.equal(heard, 1);

  assert.equal(routes.fail(7, gone, 0x0999), false);
  assert.equal(routes.fail(7, gone, 0x0200), true);
  assert.equal(routes.fail(7, gone), false);
  routes.failRequests(gone);
  assert.deepEqual([ended.length, ended.includes(-1)], [500, false]);
  removeListener();
  routes.failAll(gone);
  assert.equal(ended.length, 500);
});

test('in flight: a long queue is read in order and as fast as a short one', async () => {
  const queue = new AsyncQueue<number>();
  const count = 200_000;
  for (let i = 0; i < count; i++) queue.push(i);
  const start = performance.now();
  for (let i = 0; i < count; i++) if (queue.tryRead() !== i) assert.fail(`out of order at ${i}`);
  assert.ok(performance.now() - start < 1000, 'reading an item must not move all that are left');
  assert.equal(queue.tryRead(), undefined);

  const small = new AsyncQueue<number>(3);
  for (let i = 0; i < 100; i++) small.push(i);
  assert.deepEqual([small.tryRead(), await small.read(), small.tryRead(), small.tryRead()], [97, 98, 99, undefined]);
  small.push(1);
  small.end(gone);
  assert.equal(await small.read(), 1);
  await assert.rejects(small.read(), (e) => e === gone);
  assert.throws(() => small.tryRead(), (e) => e === gone);
});
