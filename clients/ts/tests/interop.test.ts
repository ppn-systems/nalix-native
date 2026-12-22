/**
 * Runs against a real Nalix host (tests/InteropHost). Set NALIX_INTEROP_WS, for example ws://127.0.0.1:27312/ws;
 * skipped otherwise.
 */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { CipherSuiteType, ConnectivityState, WebSocketSession } from '../src/index.js';

const url = process.env.NALIX_INTEROP_WS;
const ECHO = 0x7201;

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

test('interop: handshake, echo, rekey, cipher update and resume against a Nalix host', { skip: !url }, async () => {
  let trusted: Uint8Array | undefined;
  const first = new WebSocketSession({ url: url!, maxMessageSize: 1024 * 1024, onServerKeyTrusted: (key) => (trusted = key) });
  await first.connect();
  assert.equal((await first.connectWithResume()).resumed, false);
  assert.equal(trusted?.length, 32);

  await echo(first, new Uint8Array([1, 2, 3]));
  await echo(first, new Uint8Array(20_000).fill(7)); // compressed
  await echo(first, crypto.getRandomValues(new Uint8Array(20_000))); // incompressible
  await echo(first, new Uint8Array(500_000).fill(7)); // above the LZ4 block limit: sent uncompressed
  assert.ok((await first.ping()) >= 0);
  assert.ok(Math.abs((await first.syncTime()).offsetMs) < 5000);

  await first.rekey();
  await echo(first, new Uint8Array([4]));
  await first.updateCipher(CipherSuiteType.Salsa20Poly1305);
  await echo(first, new Uint8Array(1000).fill(5));
  await first.updateCipher(CipherSuiteType.Chacha20Poly1305);
  await echo(first, new Uint8Array([6]));
  await first.disconnect();

  const second = new WebSocketSession({ url: url!, serverPublicKey: trusted, allowTofu: false }, first.sessionState);
  assert.deepEqual(await second.connectWithResume(), { resumed: true, reason: 0 });
  await echo(second, new Uint8Array([8]));
  await second.disconnectGracefully();
  assert.equal(second.state, ConnectivityState.SHUTDOWN);
});
