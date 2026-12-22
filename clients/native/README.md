# Nalix Native Client

One client core for every native platform, for **Nalix 14.4.5** hosts. It is written once in Rust and used in two ways:

- **Rust**: the crate `nalix-native` (library name `nalix`).
- **Everything else** (C, C++, Go, Swift, Kotlin/JNI, Python, game engines): the shared or static library through the C
  ABI in [`include/nalix.h`](include/nalix.h).

Protocol fixes therefore reach every language at once. Browsers and Node.js use [`clients/ts`](../ts).

| | |
| :--- | :--- |
| Transports | `tcp://`, `ws://`, `wss://` (rustls; no OpenSSL needed) |
| Security | X25519 handshake, pinned key or trust on first use, proof of work, ChaCha20/Salsa20-Poly1305, replay window |
| Session | resume, rekey, cipher update, ping, time sync, keep-alive, auto-reconnect with re-authentication hooks |
| Requests | concurrent, retries, deadline, server retry hints, matching by content |
| Many replies | streams, whole streams with a retry, a header with several streams |
| Pushes | callbacks, queued channels, waiting for one packet |
| Messages | the types NXProto generates, in place of raw packets |

It needs an operating system with sockets and threads. Bare-metal and RTOS targets are not supported.

## Rust

```rust
use nalix::{Packet, RequestOptions, Session, SessionOptions};

let mut options = SessionOptions::new("wss://example.com/ws/"); // or tcp://host:port
options.auto_reconnect = true;

let session = Session::new(options)?;
session.connect_with_resume()?; // connect, then resume or handshake
session.on(0x0300, |push| println!("{} bytes", push.payload.len())).detach();

let reply = session.request(&Packet::new(0x0200, b"hello"), &RequestOptions::default())?;
session.disconnect();
```

Calls block. `Session` is cheap to clone and usable from any thread, so parallel requests need no async runtime.

### Messages

Name the types NXProto generated once, and sessions send and return them:

```rust
nalix::packet_messages!(LoginRequest, LoginReply, ChatMessage, HistoryQuery);
nalix::stream_messages!(HistoryItem); // has is_end_of_stream

let reply: LoginReply = session.request_message(&login, &RequestOptions::default())?;
session.on_message(|chat: &ChatMessage| println!("{}", chat.text)).detach();

for item in session.stream_messages::<HistoryItem>(&query, &StreamOptions::default())? {
    println!("{:?}", item?);
}
```

### Coming from the C# SDK

| `Nalix.SDK` | here, for messages | here, for raw packets |
| :--- | :--- | :--- |
| `SendAsync` | `send_message` | `send`, `send_with` |
| `RequestAsync<T>` | `request_message` | `request`, `request_matching` |
| `StreamAsync` | `stream_messages` | `stream` |
| `CollectStreamAsync` | `collect_messages` | `collect_stream` |
| `RequestWithStreamAsync` | `request_with_stream` | `request_with_streams` |
| `SubscribeChannel` | `message_channel` | `channel` |
| `AwaitPacketAsync` | `wait_for_message` | `wait_for` |
| `On<T>`, `OnOnce` | `on_message` | `on`, `once` |
| `SendControlAsync` | | `send_control` |
| `OnConnected`, `OnDisconnected`, `OnReady`, `OnError` | | `on_state_change`, `on_disconnected`, `on_ready`, `on_error` |

A channel's `try_receive` never blocks, so a game loop can read it every frame. Streams and channels end when the
connection does. UDP is not supported yet.

### WebSocket

`ws://` and `wss://` addresses request the subprotocol `nalix.v1`, as the C# SDK does; change `subprotocol` if the host
is set up with another. A host that has none is accepted.

## C and other languages

```bash
cargo build --release
```

This gives `target/release/` `libnalix.so` / `libnalix.dylib` / `nalix.dll` and the static library.

```c
#include "nalix.h"

nalix_config_t config;
nalix_config_init(&config, "tcp://127.0.0.1:57206");

nalix_session_t* session;
nalix_packet_t reply;
if (nalix_session_create(&config, &session) == NALIX_OK) {
    if (nalix_session_connect_with_resume(session, NULL) == NALIX_OK &&
        nalix_session_request(session, 0x0200, data, size, 0, &reply) == NALIX_OK) {
        /* reply.payload, reply.payload_len */
        nalix_packet_free(&reply);
    } else {
        nalix_error_t error;
        nalix_last_error(&error);
        fprintf(stderr, "%s: %s\n", nalix_status_name(error.code), error.message);
    }
    nalix_session_destroy(session);
}
```

A request that many packets answer is read with `nalix_session_stream` and `nalix_stream_next`; the header shows how.

Payloads are the bytes after the 6-byte frame header. The codecs NXProto generates include that header.

## Server key

Pin the server's key (`server_public_key`) where you can. Otherwise the first key is trusted: store it from
`on_server_key_trusted` (C: `nalix_session_trusted_server_key`) and pin it from then on.

## Layout

The folders are the projects of the C# repository; each only uses the ones above it.

```text
src/abstractions/   Nalix.Abstractions   packets, opcodes, reasons, status
src/environment/    Nalix.Environment    randomness, sequence counters, fragments
src/codec/          Nalix.Codec          security, protocol frames, transforms
src/sdk/            Nalix.SDK            options, transport/{extensions,internal}
src/ffi/            -                    C ABI, translation only
```

A new transport implements `FrameTransport` and is named in `frame_transport::open`. A new protocol exchange is a file in
`sdk/transport/extensions`.

## Tests

```bash
cargo test
```

```bash
../../tests/with-interop-host.sh cargo test --test interop
```

```bash
../../tests/with-interop-host.sh tests/c/run.sh
```

The last two start a real Nalix 14.4.5 host (needs the .NET 10 SDK).
