# Changelog

All notable changes to `@ppnsys/nalix-sdk` are listed here. Earlier history is in the git log.

## 0.4.0 - Unreleased

### Breaking

- **`sendJson()` and `requestJson()` send every value as JSON.** Strings are now quoted, `null` is `null`, and numbers
  and booleans, which arrived as an empty payload, are sent. Text that is JSON already and bytes go through `send()` and
  `request()`.
- `Packet.create()`, and with it `send(opcode, payload)`, sends every typed array and `DataView` as its bytes; only
  `Uint8Array` was. A number, boolean or bigint is refused with `INVALID_ARGUMENT` instead of sent as nothing.
- **Defaults as in the C# and native clients**: `maxMessageSize` is 1 MiB (was 64 KiB), `reconnectIntervalMs` 500 (was
  2000) and `maxReconnectAttempts` 0, which never gives up (was 5).
- A timeout of 0 means no limit everywhere, as in the C# SDK: `timeoutMs` of requests, `requestTimeoutMs`,
  `connectTimeoutMs` and `waitUntilReady()`. It made them fail at once.
- While a reconnect or `connectWithResume()` has opened the connection but not authenticated it yet, `send()` throws
  `UNAVAILABLE`. The host could not read such packets, or they went out unencrypted.
- `requestJson()` rejects with `DATA_LOSS` instead of a `SyntaxError` when the reply is no JSON.

### Added

- `collectStream()` and `requestWithStreams()` leave out a stream terminator, a last packet with `isTerminator` set, as
  the C# SDK does. An empty stream gives an empty list. `stream()` still yields it.
- `onError` is told when auto-reconnect gives up.
- In a browser, a pending reconnect attempt runs as soon as the browser is online again.
- **Every call that waits can be aborted** with an `AbortSignal`: new for `connect()`, `NalixClient.connect()`,
  `connectWithResume()`, `handshake()` and `resumeSession()` as the option `signal`, and for `waitUntilReady()`,
  `ping()`, `syncTime()`, `rekey()` and `updateCipher()` as the last argument. Aborting `connect()` or
  `connectWithResume()` closes the socket, unless somebody else waits for it.
- `FramePipeline.encodeOutbound()` and `FrameCipher.encryptFrame()` return a whole frame without copying its payload
  again. `solvePowChallenge()` takes a signal.

### Changed

- **Encryption is faster.** On Node.js, ChaCha20-Poly1305 is that of the runtime (OpenSSL): 60 KB take about 50 µs
  instead of 400, small packets about half the time. In browsers, which offer none, and with Salsa20, packets below a
  few hundred bytes take about a quarter less.
- **Compression is two to three times faster**, and up to ten times for data that does not compress. Decompression
  takes about half the time. Packets of typical data are the same size or up to 1.5 % larger.
- A reply finds its request, and a packet its stream, at the same cost however many are in flight. With 5000 requests
  that is six times less work. Reading from a long queue of a stream or channel no longer slows down with its length.
- A proof of work runs in slices of 8 ms, so a page stays at 60 frames per second where it stood still for 100 ms and
  more. In a hidden tab it runs at full speed. It took a second or more per 16384 hashes there and ran into the
  timeout.

### Fixed

- **Your packets no longer leave unencrypted while `connectWithResume()` runs.** Requests and streams that other parts
  of the application started meanwhile were sent at once, in plaintext when it was the first handshake. They now wait
  until the connection is authenticated, and fail with `UNAVAILABLE` when that fails. `waitUntilReady()` waits for it
  too. It rejected, or resolved before the session was authenticated.
- When the first `connectWithResume()` could not reach the server, auto-reconnect only opened the connection later,
  reported it as ready, and requests went out in plaintext. It authenticates the session now.
- `connectWithResume()` on a connection that is authenticated already does nothing. The server refused it and ended the
  connection, and with it the login.
- `connectWithResume()` called while auto-reconnect authenticates, or while another call does, shares that run. They
  replaced each other's connection.
- When the connection is lost during a resume, a handshake or a recovery callback and a state listener connects again at
  once, its connection is used, also when that is lost too. It was abandoned and that `connect()` rejected.
- A proof of work ends with its connection and with `disconnect()`. It ran on until the handshake timed out, held up the
  next reconnect that long, and its result could go out on another connection.
- `connect()` while the server is closing the connection ends the old one first: its requests fail and `onDisconnected`
  is told. The requests ran into their timeout.
- An aborted `stream()` ends at once. It went on with the packets that had arrived, and took in more until the next one
  was asked for. An aborted wait for a reconnect no longer stays registered until the reconnect ends.
- **An automatic reconnect no longer ends unencrypted.** When its handshake was cut after the key switch, the next
  attempt only reopened the connection, reported it as ready, and requests went out in plaintext. A session that has started a
  handshake or resume is now always authenticated again, also when its first handshake was cut.
- Requests and streams started between the reopening of a lost connection and its authentication wait for the
  authentication, as those made earlier did. They were sent with the old key and ran into their timeout.
- `connect()` right after `close()` opens a new connection instead of failing with the cancelled one. `close()` in a
  state listener sticks, and leaves no keep-alive timer behind.
- `NalixClient.connect()` closes its session when it rejects. With auto-reconnect it kept connecting out of reach.
- `disconnect()` cancels requests that wait to retry. They were sent again on the next connection.
- A request `predicate` that throws fails its own request. It stopped the other requests from getting their replies, and
  ended the process on Node.js.
- A reply above `maxMessageSize` fails its request with `RESOURCE_EXHAUSTED` at once instead of a timeout.
- A late reply to an earlier `ping()` or `syncTime()` no longer answers the next one, which gave a wrong clock offset.
- `ping()` and `syncTime()` made during a reconnect no longer count the wait for it, which gave a wrong clock offset.
- `disconnectGracefully()` also stops auto-reconnect while the connection is down. It did nothing then.
- `Infinity` and times above 24.8 days work as timeouts. They expired after a millisecond.
- `onJson()` reports a payload that is no JSON through `onError` instead of dropping it silently.
- Requests on a connection that is replaced after a rejected resume fail at once.

## 0.3.0 - 2026-12-22

Targets **Nalix 14.4.5** (previously 14.4.1).

### Breaking

- **Session resume needs a Nalix 14.4.4+ host.** The server's resume proof is now labelled
  (`HMAC-Keccak256(secret, "nalix.resume.response" || token || window)`), so a request proof reflected by an attacker
  no longer verifies. Against an older host, `resumeSession()` throws `UNAUTHENTICATED` and `connectWithResume()`
  falls back to a full handshake. The request proof is unchanged.
- `verifyResumeResponseProof()` checks the labelled proof; `computeResumeResponseProof()` creates it.
- A handshake that fails before the key switch (timeout, wrong server key) now leaves the previous session untouched
  and resumable, as in the C# SDK. A failure after the switch still leaves no key installed.
- `send()` / `request()` no longer modify the `Packet` they are given. `request()` rejects instead of throwing
  synchronously.

### Changed

- The package is half the size (60 kB unpacked): no source maps, and no comments in the JavaScript. The types keep theirs.

### Added

- **Packet classes**: the classes NxProto generates work in `send`, `request`, `on` and `once`, typed and without opcodes.
- **Streams**: `stream`, `collectStream` and `requestWithStreams` for requests that many packets answer.
- **Pushes without callbacks**: `channel` and `waitFor`.
- **`tryRequest`** returns failures as values, and everything that waits takes an `AbortSignal`.
- **Request retries** (`RequestOptions`): `retryCount`, `retryDelayMs`, `deadlineMs`, `retryOnRejection`,
  `maxRetryAfterMs`. All off by default. Every attempt keeps the sequence ID.
- **Server retry hints:** a rejected request exposes `details.retryAfterMs` and `details.credit`. A FAIL directive with
  opcode 0 ("not stated") now matches by sequence ID.
- **`updateCipher(suite)`** switches a running session between ChaCha20-Poly1305 and Salsa20-Poly1305.
- **TOFU pinning:** a key trusted on first use is pinned for the session; `onServerKeyTrusted` hands it out for storage.
- **`waitUntilReady()` / `onReady()`**, and the `onResumed` / `onReauthenticate` hooks that run after an automatic
  reconnect, before the session counts as ready. Requests made while reconnecting wait for the recovery.
- **Keep-alive** options `heartbeatTimeoutMs` and `heartbeatMissThreshold`: the connection is dropped after 3 missed
  PONGs in a row. Reconnect backoff has a cap (`maxReconnectDelayMs`) and +/-20% jitter.

### Fixed

- Payloads above 256 KiB are sent uncompressed. Hosts silently drop a compressed frame that inflates past that limit, so
  such requests ran into their timeout.
- Replies the server encrypted just before it read a `rekey()` no longer fail with an authentication error: the previous
  key still decrypts them, until the first frame under the new key.
- `disconnect()` during a resume no longer reopens the connection for a fallback handshake.
- `disconnect()` while connecting rejects `connect()` at once and the late open is ignored.
- A drop during an automatic reconnect no longer schedules two attempts.
- Sending the same `Packet` object twice no longer encrypts it twice.
- Envelope sequence number 0 is always refused. Invalid server times are refused by `syncTime()`.

### Structure

- One package; folders mirror the .NET projects: `abstractions`, `environment`, `codec`, `sdk`. A test enforces that
  imports only point in that direction. The package root exports what it did before.

## 0.2.0 - 2026-11-26

Targets **Nalix 14.4.1** (previously 14.3.9). Ports the client-relevant protocol changes of Nalix 14.3.10, 14.4.0
and 14.4.1. No change to the 6-byte frame header, the envelope format or the handshake cryptography.

### Fixed

- **Rekey switches keys at the same point as the host.** The host switches to the new key (and restarts its
  sequence counters) as soon as it reads `SESSION_REKEY`, but the SDK switched only when `SESSION_REKEY_ACK`
  arrived. Any frame sent in between was encrypted under the old key and could not be decrypted by the host.
  `rekey()` now switches the key and restarts both sequence counters right after the request is written, keeps
  the new key if the ACK is lost, and leaves the old key in place if the request could not be sent (nalix#510).
- **Sequence counters follow the host.** A full handshake restarts both envelope sequence directions at 0 (the host
  restarts its own when it installs the key, nalix#545), a rekey restarts them, and connect/resume keep them (the
  host restores its counters on resume, nalix#479). Previously the counter never restarted, and a session
  resumed from a new session object started again at 1, below the host's restored counter.
- **The send counter no longer wraps.** At 2^32 - 1 it throws `RESOURCE_EXHAUSTED` instead of reusing sequence
  numbers under the same key.
- **Resume fallback uses a fresh connection.** After the host rejects a resume it ends the connection;
  `connectWithResume()` now always reconnects before the fallback handshake instead of racing the close.
  A connection lost during resume returns `NETWORK_ERROR` rather than throwing.
- **Auto-reconnect re-authenticates.** A reconnected transport of an authenticated session now runs
  `connectWithResume()` before the backoff resets. Before, it kept sending frames under a key the new connection
  did not know, and hosts close unauthenticated connections after their handshake timeout (nalix#486).
  `disconnect()` during a reconnect stops it. New option `resumeOnReconnect` (default `true`).
- **A late close event of a replaced socket** no longer drains the requests or changes the state of the new
  connection.
- **A failed handshake** clears the half-installed key and token.

### Added

- **Proof-of-work admission.** When the host answers `SESSION_INIT` with `ERROR` / `POW_REQUIRED`, the handshake
  sends `POW_REQUEST`, solves the `POW_CHALLENGE` (`solvePowChallenge`), sends `POW_PROOF` and re-sends
  `SESSION_INIT`. The solve yields to the event loop and is bounded by the handshake timeout (nalix#469).
- **Inbound replay protection.** Encrypted frames are checked against a 32-slot sliding window (`SequenceCounter`,
  a port of the host's). Replays are dropped and reported through `onError` with `ALREADY_EXISTS` /
  `REPLAY_DETECTED`, without failing pending requests.
- **Server FAIL directives fail the request.** A `SYSTEM_DIRECTIVE` `FAIL` that echoes a request's sequence ID and
  names its opcode in `Arg0` (the host sends `RATE_LIMITED` / `RETRY` / `IS_TRANSIENT` when it drops a request under
  backpressure, nalix#520) rejects that request at once with `RESOURCE_EXHAUSTED` (or the status matching the
  reason) instead of a timeout. `decodeDirective`, `encodeDirective`, `directiveToStatus`.
- **WebSocket close status.** Requests drained by a close reject with the close code and reason in
  `NalixStatus.details` (`1001` -> `UNAVAILABLE` / `SERVER_SHUTDOWN`, `1009` -> `RESOURCE_EXHAUSTED`), matching the
  close frames the host now sends (nalix#519, #534, #544). `session.lastClose` records how the last connection ended.
- **Bounded closing handshake.** `disconnect()` waits for the peer's close frame for at most 2 s
  (`CLOSE_HANDSHAKE_TIMEOUT_MS`, the host's bound) so frames written just before, such as the `DISCONNECT` of
  `disconnectGracefully()`, are delivered. The state still becomes `SHUTDOWN` immediately.
- `NalixStatus.details` (`reason`, `advice`, `transient`, `closeCode`, `closeReason`).
- Protocol constants: `ProtocolOpCode.DATAGRAM_TICKET` (0x000C), `TUNNEL_CHALLENGE` (0x00F1), `TUNNEL_PROOF`
  (0x00F2) and the other extension opcodes; the complete `ProtocolReason` table; `ProtocolAdvice`; `ControlFlags`.
- `SDK_VERSION`, `NALIX_TARGET_VERSION` (`'14.4.1'`), `NALIX_PROTOCOL_MAJOR`.
- `resetSequenceCounters()` and `reconnectForResumeFallback()` on sessions, as in the C# SDK.

### Changed

- The handshake fetches the TOFU key after `SESSION_CHALLENGE`, as the C# SDK does, and sends every handshake
  frame explicitly in plaintext. `timeoutMs` now bounds the whole handshake, not each step.
- `SessionState` holds the envelope sequence counters (`sendSequence`, `receiveSequence`); `reset()` clears them.
- The default request matcher no longer treats a `SYSTEM_DIRECTIVE` with the same sequence ID as the reply.
- `PacketFlags.RELIABLE`, `UNRELIABLE` and `ACKNOWLEDGED` are deprecated: Nalix 14.4.0 removed them.

### Not ported

- Datagram sessions (NDP, `DatagramSession`, `DATAGRAM_TICKET` exchange): browsers have no UDP socket. Only the
  opcode is defined.
- Graceful-close drain on the host side (nalix#554): merged after 14.4.1 and not in a release yet. The browser
  WebSocket already reads until the peer's close frame.
- .NET-only changes: buffer leases, analyzers, pooling, telemetry, sample and benchmark updates.

## 0.1.3 - 2026-11-04

### Fixed

- **LZ4 payloads from the Nalix host no longer fail.** `FrameCompression` now reads and writes the raw LZ4 block format, as the host does. Previously it used the LZ4 *frame* format, so every compressed reply failed with `DATA_LOSS: invalid magic number`, the frame was dropped, and the request timed out with `DEADLINE_EXCEEDED`. Compressed client-to-server frames were also invalid.
- **Encoder honours the LZ4 end-of-block rules.** The last 5 bytes are literals and the last match starts at least 12 bytes before the end. Blocks that break these are rejected by the reference decoder.
- **Corrupt or inconsistent compressed input is rejected.** The decoder bounds-checks every read and write. It returns `DATA_LOSS` for truncated blocks, invalid match offsets, a `CompressedLength` that does not match the frame, a decoded size that differs from `OriginalLength`, or an implausible expansion ratio. Out-of-range `OriginalLength` (<= 0 or above 64 MiB) returns `INVALID_ARGUMENT`.
- **Inbound decode failures are no longer swallowed.** When an inbound frame fails to decrypt, decompress or parse, the pending request whose sequence ID matches the frame is rejected with that failure status. Frames larger than `maxMessageSize` are reported the same way.

### Added

- `onError(callback)` on sessions. It receives a `NalixStatus` for every inbound frame that could not be decoded, including frames with no matching request.

### Changed

- Removed the `lz4js` and `@types/lz4js` dependencies. LZ4 encoding and decoding are implemented in `src/compression.ts`. The test suite checks them against golden frames produced by the reference LZ4 library.
