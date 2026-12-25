/**
 * Runs against a real Nalix host (tests/Nalix.InteropHost). Set NALIX_INTEROP_WS, for example ws://127.0.0.1:27312/ws;
 * skipped otherwise.
 */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { CipherSuiteType, ConnectivityState, Packet, WebSocketSession } from '../src/index.js';
import { CountPacket, EchoPacket } from './packets/packets.js';

const url = process.env.NALIX_INTEROP_WS;
const ECHO = 0x7201;
const COUNT = 0x7202;

function echoPayload(data: Uint8Array): Uint8Array {
  const payload = new Uint8Array(4 + data.length);
  new DataView(payload.buffer).setInt32(0, data.length, true);
  payload.set(data, 4);
  return payload;
}

async function echo(session: WebSocketSession, data: Uint8Array): Promise<void> {
  const payload = echoPayload(data);
  assert.deepEqual((await session.request(ECHO, payload)).payload, payload);
}

/** Frames of all sizes around the limits of LZ4 and the ciphers, which the host has to decrypt, decompress and send back. */
async function sizes(session: WebSocketSession): Promise<void> {
  const lengths = [...Array(80).keys(), 123, 252, 255, 256, 507, 508, 509, 1000, 4096, 65_531, 65_536];
  for (const length of lengths) {
    const noise = crypto.getRandomValues(new Uint8Array(length));
    await echo(session, new Uint8Array(length).fill(7));
    await echo(session, noise);
    // Noise, a run and the same noise again: a long match far back.
    await echo(session, new Uint8Array(Buffer.concat([noise, new Uint8Array(length), noise])));
  }
}

/** The host answers with `n` packets: int32 number, bool last. */
async function count(session: WebSocketSession, n: number): Promise<void> {
  const payload = new Uint8Array(5);
  new DataView(payload.buffer).setInt32(0, n, true);
  const request = Packet.create(COUNT, payload);
  const numbers: number[] = [];
  for await (const packet of session.stream(request, COUNT, { isEnd: (p) => p.payload[4] === 1, inactivityTimeoutMs: 5000 })) {
    numbers.push(new DataView(packet.payload.buffer, packet.payload.byteOffset).getInt32(0, true));
  }
  assert.deepEqual(numbers, Array.from({ length: n }, (_, i) => i));
}

test('interop: handshake, echo, rekey, cipher update and resume against a Nalix host', { skip: !url }, async () => {
  let trusted: Uint8Array | undefined;
  const first = new WebSocketSession({ url: url!, compressionThreshold: 1, onServerKeyTrusted: (key) => (trusted = key) });
  await first.connect();
  assert.equal((await first.connectWithResume()).resumed, false);
  assert.equal(trusted?.length, 32);

  await echo(first, new Uint8Array([1, 2, 3]));
  await echo(first, new Uint8Array(20_000).fill(7)); // compressed
  await echo(first, crypto.getRandomValues(new Uint8Array(20_000))); // incompressible
  await echo(first, new Uint8Array(500_000).fill(7)); // above the LZ4 block limit: sent uncompressed
  await sizes(first);
  await count(first, 1);
  await count(first, 200);

  // The same with the classes NxProto generates from tests/Nalix.InteropHost.
  const message = new EchoPacket();
  message.data = new Uint8Array(5000).fill(7);
  assert.deepEqual((await first.request(message, EchoPacket)).data, message.data);
  const query = new CountPacket();
  query.value = 50;
  const items = await first.collectStream(query, CountPacket);
  assert.deepEqual(items.map((i) => i.value), Array.from({ length: 50 }, (_, i) => i));
  query.value = 0;
  assert.deepEqual(await first.collectStream(query, CountPacket), []); // the host sends a terminator only
  assert.ok((await first.ping()) >= 0);
  assert.ok(Math.abs((await first.syncTime()).offsetMs) < 5000);

  await first.rekey();
  await echo(first, new Uint8Array([4]));
  await first.updateCipher(CipherSuiteType.Salsa20Poly1305);
  await sizes(first);
  await first.updateCipher(CipherSuiteType.Chacha20Poly1305);
  await echo(first, new Uint8Array([6]));
  await first.disconnect();

  const second = new WebSocketSession({ url: url!, serverPublicKey: trusted, allowTofu: false }, first.sessionState);
  assert.deepEqual(await second.connectWithResume(), { resumed: true, reason: 0 });
  await echo(second, new Uint8Array([8]));
  await second.disconnectGracefully();
  assert.equal(second.state, ConnectivityState.SHUTDOWN);
});

test('interop: a request made as soon as a lost connection is open again waits for the resume', { skip: !url }, async () => {
  const session = await WebSocketSession.connect({ url: url!, autoReconnect: true, reconnectIntervalMs: 5 });
  const payload = echoPayload(new Uint8Array([1, 2, 3]));
  const early = new Promise<Packet>((resolve, reject) =>
    session.onStateChange((state) => {
      if (state === ConnectivityState.READY) session.request(ECHO, payload, { timeoutMs: 3000 }).then(resolve, reject);
    })
  );
  (session as any)._connection._ws.close();
  assert.deepEqual((await early).payload, payload);
  await session.disconnect();
});
