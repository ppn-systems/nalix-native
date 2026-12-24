# TypeScript guide

How to use [`@ppnsys/nalix-sdk`](../../clients/ts) in browsers and on Node.js 22 or later. The packets are those of the
[example contracts](../../examples/contracts).

```bash
npm install @ppnsys/nalix-sdk
```

## Connecting

```typescript
import { NalixClient } from '@ppnsys/nalix-sdk';

const client = await NalixClient.connect('wss://example.com/ws/');
```

`connect` opens the connection and authenticates it. For options, see
[Reconnecting](#reconnecting-keep-alive-and-server-trust).

## Packet classes

Pass the classes [NxProto](nxproto.md) generates from your C# packets. Requests, replies and pushes are then typed and
need no opcodes:

```typescript
import { ChatMessage, HistoryItem, HistoryQuery, LoginReply, LoginRequest, LoginStatus } from './packets.js';

const login = new LoginRequest({ user: 'ana', password: 'secret' });
const reply = await client.request(login, LoginReply); // reply: LoginReply
if (reply.status === LoginStatus.Accepted) console.log(`signed in as ${reply.userId}`);

client.on(ChatMessage, (chat) => console.log(chat.sentAt.toLocaleTimeString(), chat.sender, chat.text));
client.send(new ChatMessage({ text: 'hello', sentAt: new Date() }));

// Failures as values instead of exceptions
const outcome = await client.tryRequest(login, LoginReply);
if (!outcome.ok) console.log(outcome.kind, outcome.error.message); // timeout, rejected, unavailable, ...
```

A constructor takes any of the members, and the others start empty. What each becomes is in the
[type mapping](../type-mapping.md).

Many packets in reply to one request, up to the one whose `isEndOfStream` is set:

```typescript
const query = new HistoryQuery({ limit: 50 });
for await (const item of client.stream(query, HistoryItem, { inactivityTimeoutMs: 10000 })) console.log(item.text);

const all = await client.collectStream(query, HistoryItem); // asks again once if it stalls
```

`requestWithStreams` is for a reply with a header packet and one or more streams after it. Both leave out a last packet
whose `isTerminator` is set too (`IPacketStreamTerminator` in C#), with which a server ends an empty stream; `stream`
yields it.

Pushes without callbacks:

```typescript
const chats = client.channel(ChatMessage, { capacity: 100 }); // drops the oldest when full
for await (const chat of chats) console.log(chat.text);       // or chats.tryReceive() once per frame

const next = await client.waitFor(ChatMessage, (chat) => chat.sender === 'ana', { timeoutMs: 30000 });
```

An opcode works in place of a class for `stream`, `channel` and `waitFor`; they then give raw packets.

### Giving up

Everything that waits takes an `AbortSignal`: as the option `signal`, or as the last argument where a call has no
options (`ping`, `syncTime`, `waitUntilReady`, `rekey`, `updateCipher`). It then rejects with `CANCELLED`:

```typescript
const page = new AbortController();
const client = await NalixClient.connect(url, { signal: page.signal });
const reply = await client.request(login, LoginReply, { signal: page.signal });
const rttMs = await client.ping(3000, page.signal);

page.abort(); // the user went elsewhere
```

Aborting `connect` or `connectWithResume` closes the socket and does not start auto-reconnect. One that is running
already goes on, and so does a connection that somebody else waits for. Once `onReady` runs, an abort comes too late and
changes nothing. An aborted request may still be processed by the server. `disconnect` takes no signal: it waits two
seconds at most, and the session is over as soon as it is called.

### Coming from the C# SDK

| `Nalix.SDK` (C#) | here |
| --- | --- |
| `SendAsync`, `SendControlAsync` | `send`, `sendControl` |
| `RequestAsync<T>`, `TryRequestAsync<T>` | `request`, `tryRequest` |
| `StreamAsync`, `CollectStreamAsync`, `RequestWithStreamAsync` | `stream`, `collectStream`, `requestWithStreams` |
| `SubscribeChannel`, `AwaitPacketAsync` | `channel`, `waitFor` |
| `On<T>`, `OnOnce` | `on`, `once` |
| `OnConnected`, `OnDisconnected`, `OnReady`, `OnError` | `onStateChange`, `onDisconnected`, `onReady`, `onError` |

## Speed

Roughly, on one core of a small cloud server, for encrypting or decrypting one packet:

| Payload | Node.js, ChaCha20 | Browser, or Salsa20 |
| ---: | ---: | ---: |
| 64 B | 10 µs | 10-15 µs |
| 1 KB | 10-20 µs | 20 µs |
| 60 KB | 50 µs | 450 µs |

Node.js brings ChaCha20-Poly1305, browsers do not, so there it is computed in JavaScript. Payloads from
`compressionThreshold` (512 bytes) on are compressed first, at about 150 to 300 bytes per µs. Turn that off with
`compressionEnabled: false` when you send images or other data that is compressed already.

Under attack a host may ask for a proof of work before the handshake. It is computed in slices of 8 ms, so the page
stays responsive, and at full speed in a hidden tab. It counts towards the timeout of the handshake.

## JSON

Without generated classes, send objects as JSON:

```typescript
interface UserProfile {
  id: number;
  name: string;
  role: string;
}

const profile = await client.requestJson<UserProfile>(0x0200, { userId: 42 });
console.log(`Hello, ${profile.name} (${profile.role})`);
```

Pushes work the same way:

```typescript
interface Notice {
  from: string;
  text: string;
}

const sub = client.onJson<Notice>(0x0300, (msg, packet) => {
  console.log(`[${msg.from}]: ${msg.text} (seq: ${packet.sequenceId})`);
});

sub.unsubscribe();
```

A payload that is no JSON goes to `onError`. To send without waiting for a reply:

```typescript
const seq = client.sendJson(0x0400, { status: 'ONLINE', timestamp: Date.now() });
```

`sendJson` and `requestJson` encode any value, strings included. Text that is JSON already and bytes (`Uint8Array`, any
other view, `ArrayBuffer`) go through `send` and `request` as they are.

## Errors

Inbound frames that cannot be decrypted, decompressed or parsed are reported through `onError`. If the frame's
sequence ID matches an in-flight request, that request rejects with the same `NalixStatus` (for example `DATA_LOSS`)
instead of timing out:

```typescript
client.onError((err) => {
  console.warn(`Dropped inbound frame: ${err.code} ${err.message}`);
});
```

### Requests the server rejected

When the host drops a request under backpressure it answers with a `SYSTEM_DIRECTIVE` (`FAIL` / `RATE_LIMITED` /
advice `RETRY`, flagged transient) that echoes the request's sequence ID. The request rejects at once instead of
timing out. `details.retryAfterMs` and `details.credit` carry the server's hints when it sent any:

```typescript
try {
  await client.request(0x0200, payload);
} catch (err) {
  if (err instanceof NalixStatus && err.details?.advice === ProtocolAdvice.RETRY) {
    console.log(`server asks to wait ${err.details.retryAfterMs ?? 0} ms`);
  }
}
```

The SDK can retry for you, inside one overall deadline. Use it for idempotent requests: a reply can be lost after the
server has done the work.

```typescript
await client.request(0x0200, payload, {
  timeoutMs: 2000,        // per attempt
  retryCount: 3,          // extra attempts after a timeout
  retryDelayMs: 200,      // doubles, +/-20% jitter
  retryOnRejection: true, // also when the server rejects with advice RETRY
  deadlineMs: 10000,      // everything together
});
```

A `timeoutMs` of 0 or `Infinity` sets no limit, here as in every other call. Frames above `maxMessageSize` (1 MiB, as in
the host) are refused on both sides: the request fails with `RESOURCE_EXHAUSTED`.

## Ping and time

```typescript
const rttMs = await client.ping();
console.log(`RTT: ${rttMs.toFixed(2)} ms`);

const { rttMs: syncRtt, offsetMs } = await client.syncTime();
console.log(`Server offset: ${offsetMs.toFixed(2)} ms`);
```

## Disconnecting and resuming

```typescript
await client.disconnectGracefully();

const { resumed } = await client.connectWithResume();
console.log(`Session resumed: ${resumed}`);
```

If the host rejects the resume (for example `SESSION_EXPIRED`), it ends that connection; `connectWithResume()`
then opens a fresh connection and runs a full handshake, and `reason` says why the resume failed.
Calling it while another call or auto-reconnect does the same is fine: they share one connection and one result. On a
connection that is authenticated already it does nothing.

To resume from a new session object (for example after the page created its client anew), pass the old
`SessionState` to the constructor. It carries the key, the token and the envelope sequence counters:

```typescript
const next = new NalixClient(url, previous.sessionState);
await next.connectWithResume();
```

## How connections end

Nalix hosts end WebSocket connections with a close frame: `1000` for a normal close, `1001` when the host shuts
down and `1009` when a message is larger than the host allows. In-flight requests reject with a `NalixStatus`
whose `details.closeCode` / `details.closeReason` carry it (`1001` maps to `UNAVAILABLE` with reason
`SERVER_SHUTDOWN`), and `session.lastClose` records how the last connection ended.

`disconnect()` sends a `1000` close frame and waits for the peer's close frame, at most 2 seconds
(`CLOSE_HANDSHAKE_TIMEOUT_MS`, the bound the host uses), so a `DISCONNECT` control frame written just before
reaches the host. The state is `SHUTDOWN` immediately; `close()` does the same without waiting.

Hosts close connections that do not authenticate within their handshake timeout. `NalixClient.connect(url)` and
`connectWithResume()` connect and authenticate in one go. After `connect()` alone, run `handshake()` at once: until it
is done, packets go out unencrypted.

## Reconnecting, keep-alive and server trust

```typescript
const client = new NalixClient({
  url: 'wss://example.com/ws/',
  autoReconnect: true,
  heartbeatIntervalMs: 15000, // ping; 3 missed PONGs drop the connection
  serverPublicKey: loadKey(), // undefined on first use: the key is then trusted once and pinned
  onServerKeyTrusted: (key) => storeKey(key),
});

// The server knows nothing about the old session after a full handshake: log in again before the client is "ready".
client.onReauthenticate = () => login(client);

await client.connectWithResume();
await client.waitUntilReady(10000); // returns at once, or when a running reconnect has finished
```

A session that was authenticated is authenticated again on every reconnect, by a resume or a full handshake. The state
`READY` only says that the connection is open; `onReady` runs when it is authenticated. Until then requests and streams
wait, and `send` throws `UNAVAILABLE`. The same holds while your own `connectWithResume()` runs.

Reconnecting starts after `reconnectIntervalMs` (500), doubles the wait up to `maxReconnectDelayMs` (30000), and runs at
once when the browser is online again. It goes on until `disconnect()`; with `maxReconnectAttempts` set it gives up
after as many, which `onError` reports. When the server cannot be reached at first, `connectWithResume()` rejects, and
reconnecting goes on in the background. When `NalixClient.connect(...)` rejects, nothing is left running.

Hosts set up with a WebSocket subprotocol also accept clients that request none, so `subprotocol` can be left out.
Browsers refuse a host that does not answer the one they requested.

`client.updateCipher(CipherSuiteType.Salsa20Poly1305)` switches the cipher of a running session.
