# Rust guide

How to use the crate [`nalix-native`](../../clients/native), whose library is named `nalix`. The packets are those of the
[example contracts](../../examples/contracts).

```toml
[dependencies]
nalix-native = { git = "https://github.com/ppn-systems/nalix-native" }
```

## Sessions

```rust
use nalix::{Packet, Session, SessionOptions};

fn hello() -> nalix::Result<()> {
    let mut options = SessionOptions::new("wss://example.com/ws/"); // or tcp://host:port
    options.auto_reconnect = true;

    let session = Session::new(options)?;
    session.connect_with_resume()?; // connect, then resume or handshake

    let reply: Packet = session.request(&Packet::new(0x0200, b"hello"))?;
    println!("{} bytes", reply.payload.len());
    session.disconnect();
    Ok(())
}
```

Calls block. A `Session` is cheap to clone and can be used from any thread, so requests run in parallel without an async
runtime.

## Packets

Put the files NxProto generated next to each other and declare both. `packets_client.rs` tells sessions about the packets:

```rust
mod packets;
mod packets_client;
```

Sessions then send and return them:

```rust
use nalix::Session;
use crate::packets::{ChatMessage, DateTime, HistoryItem, HistoryQuery, LoginReply, LoginRequest, LoginStatus};

fn chat(session: &Session) -> nalix::Result<()> {
    let login = LoginRequest { user: "ana".into(), password: "secret".into(), ..Default::default() };
    let reply: LoginReply = session.request(&login)?;
    if reply.status != LoginStatus::ACCEPTED {
        println!("{:?}", reply.status); // WrongPassword
        return Ok(());
    }
    println!("signed in as {}", reply.user_id);

    session.on(|chat: &ChatMessage| println!("{} {}: {}", chat.sent_at, chat.sender, chat.text)).detach();
    session.send(&ChatMessage { text: "hello".into(), sent_at: DateTime::now(), ..Default::default() })?;

    for item in session.stream::<HistoryItem>(&HistoryQuery { limit: 50, ..Default::default() })? {
        println!("{}", item?.text);
    }
    Ok(())
}
```

- Every call that waits has a second form with options: `request_with`, `stream_with`, `collect_with`.
- `Packet` is the raw form and works in the same places: `session.request::<Packet>(&login)`.
- A `channel` collects pushes instead of calling back. Its `try_receive` never blocks, so a game loop can read it every
  frame. Streams and channels end when the connection does.

What the members of a packet become is in the [type mapping](../type-mapping.md).

## Coming from the C# SDK

| `Nalix.SDK` | here |
| :--- | :--- |
| `SendAsync`, `SendControlAsync` | `send`, `send_with`, `send_control` |
| `RequestAsync<T>` | `request`, `request_with`, `request_matching` |
| `StreamAsync` | `stream`, `stream_with`, `stream_until` |
| `CollectStreamAsync` | `collect`, `collect_with`, `collect_until` |
| `RequestWithStreamAsync` | `request_with_stream`, `request_with_streams` |
| `SubscribeChannel` | `channel`, `channel_opcode` |
| `AwaitPacketAsync` | `wait_for` |
| `On<T>`, `OnOnce` | `on`, `once`, `on_opcode`, `once_opcode`, `on_packet` |
| `OnConnected`, `OnDisconnected`, `OnReady`, `OnError` | `on_state_change`, `on_disconnected`, `on_ready`, `on_error` |

## Server key

Pin the key of the server with `server_public_key` where you can. Otherwise the first key is trusted: store it from
`on_server_key_trusted` and pin it from then on.

## Features

`tls`, on by default, allows `wss://`. Without it the crate needs no C or assembly code.
