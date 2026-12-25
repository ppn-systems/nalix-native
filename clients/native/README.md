# Nalix native client

One client core for every native platform. It is written once in Rust and used in two ways:

- **Rust**: the crate `nalix-native`. See the [Rust guide](../../docs/guides/rust.md).
- **Everything else**: a shared or static library with a C ABI, [`nalix.h`](include/nalix.h). See the
  [C guide](../../docs/guides/c.md).

| | |
| :--- | :--- |
| Transports | `tcp://`, `ws://`, `wss://` (rustls, no OpenSSL) |
| Security | X25519 handshake, pinned key or trust on first use, proof of work, ChaCha20-Poly1305 and Salsa20-Poly1305, replay window, rekey |
| Sessions | Resume, keep-alive, ping, time sync, reconnects with hooks to log in again |
| Requests | Concurrent, with retries, a deadline, the retry hints of the server, and tokens to cancel them |
| Many replies | Streams that can be cancelled |
| Pushes | Callbacks, channels, waiting for one packet |
| Packets | The types [NxProto](../../nxproto) generates, or raw ones |

It needs an operating system with sockets and threads. Browsers use the [TypeScript client](../ts).

[Platforms](../../docs/compatibility.md) · [Architecture](../../docs/architecture.md) · [Changes](CHANGELOG.md)
