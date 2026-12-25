/**
 * The calls NxProto generates from the interface IInterop of tests/Nalix.InteropHost. Set NALIX_INTEROP_WS to make them
 * against that host; otherwise only a session that stands in for one is called.
 */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { NalixStatus, StatusCode, WebSocketSession } from '../src/index.js';
import { InteropClient } from './packets/packets_client.js';
import { CountPacket, EchoPacket } from './packets/packets.js';

const url = process.env.NALIX_INTEROP_WS;

test('services: every call names its packets and passes its options on', async () => {
  const calls: unknown[][] = [];
  const record = (result: unknown) => (...args: unknown[]) => (calls.push(args), result);
  const interop = new InteropClient({ send: record(7), request: record('reply'), stream: record('items') } as any);
  const [echo, count] = [new EchoPacket(), new CountPacket()];

  assert.equal(await interop.echo(echo, { timeoutMs: 1 }), 'reply');
  assert.equal(interop.count(count, { inactivityTimeoutMs: 2 }), 'items');
  assert.equal(interop.post(echo, { encrypt: true }), 7);
  assert.deepEqual(calls, [
    [echo, EchoPacket, { timeoutMs: 1 }],
    [count, CountPacket, { inactivityTimeoutMs: 2 }],
    [echo, { encrypt: true }],
  ]);
});

test('services: calls to a Nalix host', { skip: !url }, async () => {
  const session = new WebSocketSession({ url: url! });
  await session.connectWithResume();
  const interop = new InteropClient(session);
  const hello = new EchoPacket({ data: new Uint8Array([1, 2, 3]) });

  assert.deepEqual((await interop.echo(hello)).data, hello.data);
  await assert.rejects(
    interop.echo(hello, { predicate: () => false, timeoutMs: 50 }),
    (error) => error instanceof NalixStatus && error.code === StatusCode.DEADLINE_EXCEEDED
  );

  const values: number[] = [];
  for await (const item of interop.count(new CountPacket({ value: 3 }), { inactivityTimeoutMs: 5000 })) {
    values.push(item.value);
  }
  assert.deepEqual(values, [0, 1, 2]);

  const echoed = session.waitFor(EchoPacket, undefined, { timeoutMs: 5000 });
  interop.post(hello);
  assert.deepEqual((await echoed).data, hello.data);
  await session.disconnect();
});
