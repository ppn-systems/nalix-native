# Rust guide

How to use the crate [`nalix-native`](../../clients/native), whose library is named `nalix`. The packets are those of the
[example contracts](../../examples/contracts).

```toml
[dependencies]
nalix-native = { git = "https://github.com/ppn-systems/nalix-native" }
```

## Sessions

```rust
use nalix::{Packet, RequestOptions, Session, SessionOptions};

fn hello() -> nalix::Result<()> {
    let mut options = SessionOptions::new("wss://example.com/ws/"); // or tcp://host:port
    options.auto_reconnect = true;

    let session = Session::new(options)?;
    session.connect_with_resume()?; // connect, then resume or handshake

    let reply = session.request(&Packet::new(0x0200, b"hello"), &RequestOptions::default())?;
    println!("{} bytes", reply.payload.len());
    session.disconnect();
    Ok(())
}
```

Calls block. A `Session` is cheap to clone and can be used from any thread, so requests run in parallel without an async
runtime.

## Packets

Name the types NxProto generated once. Sessions then send and return them:

```rust
use nalix::{RequestOptions, Session, StreamOptions};

nalix::packet_messages!(LoginRequest, LoginReply, ChatMessage, HistoryQuery);
nalix::stream_messages!(HistoryItem); // has is_end_of_stream

fn chat(session: &Session) -> nalix::Result<()> {
    let login = LoginRequest { user: "ana".into(), ..Default::default() };
    let reply: LoginReply = session.request_message(&login, &RequestOptions::default())?;
    println!("accepted: {}", reply.accepted);

    session.on_message(|chat: &ChatMessage| println!("{}", chat.text)).detach();

    let query = HistoryQuery { limit: 50, ..Default::default() };
    for item in session.stream_messages::<HistoryItem>(&query, &StreamOptions::default())? {
        println!("{}", item?.text);
    }
    Ok(())
}
```

A channel collects pushes instead of calling back. Its `try_receive` never blocks, so a game loop can read it every frame.
Streams and channels end when the connection does.

## Coming from the C# SDK

| `Nalix.SDK` | Generated packets | Raw packets |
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

## Server key

Pin the key of the server with `server_public_key` where you can. Otherwise the first key is trusted: store it from
`on_server_key_trusted` and pin it from then on.

## Features

`tls`, on by default, allows `wss://`. Without it the crate needs no C or assembly code.
