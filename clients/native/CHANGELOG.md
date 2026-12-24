# Changelog

## 0.4.0 - Unreleased

### Breaking

- `StreamMessage` has a method `is_terminator`, with a default. `collect`, `collect_with` and `request_with_stream` leave
  out a last packet for which it is true, as `CollectStreamAsync` of the C# SDK does.
- `wait_until_ready`, and requests that wait for a reconnect, fail with `CANCELLED` instead of `UNAVAILABLE` when the
  session is disconnected meanwhile.
- A connection that `connect_with_resume` replaces itself after a failed resume is not reported by `on_disconnected` any
  more, as in the C# SDK. It is reported when it cannot be replaced.

### Added

- `packet_messages!` takes a section `; stream_terminated:` for packets with a field `is_terminator`.
- `cancel_handle()` ends a stream or channel from another thread without closing the session.
- `CancelToken` does so for every other call: what `session.with_cancel(&token)` waits for ends at once with `CANCELLED`
  when the token is cancelled. That covers requests with their pauses and the wait for a reconnect, streams, `wait_for`,
  connecting and the proof of work.
- C ABI: `nalix_cancel_token_create`, `nalix_cancel_token_cancel` and `nalix_cancel_token_destroy`, and the member `cancel`
  at the end of `nalix_request_options_t`.
- `request_opcode`, `stream_opcode` and `collect_opcode`, for bindings that know the opcode only at run time, and
  `PacketStream::next_timeout`, which reads without ending the stream when nothing arrives.
- `disconnect()` ends a running connect at once, name lookup and proof of work included. `connect_timeout` covers the name
  lookup too.
- C ABI: `nalix_session_on_resumed` and `nalix_session_on_reauthenticate`, to log in again during a reconnect.
- C ABI: `nalix_session_channel`, `nalix_stream_next_timeout` and `nalix_stream_cancel`.
- C ABI: `nalix_session_request_with` with retries, a deadline and encryption; `nalix_session_send_with` with encryption and
  a sequence id.
- C ABI: `nalix_session_add_root_certificate`, for `wss://` with a private certificate authority.
- C ABI: `nalix_config_init_sized`. `nalix_config_init` is now a macro that passes the size of the struct, so that a newer
  library works with programs built earlier. Programs built with 0.3.0 keep working.

### Changed

- Faster, most of all with many small packets. Measured over loopback with encrypted packets of 32 bytes: receiving a flood
  of pushes takes about half the time, and a request about a quarter less. A message of 1 MiB takes about a third less. The
  client uses a quarter to three quarters less CPU time for them.
- Packets that are sent quickly one after the other leave in one write.
- With the feature `tls`, ChaCha20-Poly1305 comes from `ring`, which `wss://` already used. Without it the crate still needs
  no C or assembly code.
- `handshake()` and `resume()` do nothing when the connection is authenticated already. Servers refuse a second handshake.
- Requests of other threads wait while the application runs `connect_with_resume()`, as they do during an automatic
  reconnect. When it fails, the session carries no requests until it is authenticated: they fail with `UNAVAILABLE`.
  Sessions that only call `connect()` are not affected.

### Fixed

- Two threads that authenticated the same session at once broke each other's handshake. One now does it and the other uses
  the result.
- When the handshake of `connect_with_resume()` failed, the next call failed too: it used the same connection, and servers
  accept only one handshake on each. It takes a new one now.
- Requests sent by other threads during `connect_with_resume()` could leave unencrypted, before the authentication.
- What other threads sent during `rekey()` or `update_cipher()` could be lost, for servers switch a moment after they have
  read the request. It waits for the server now. Two such calls at once could leave the session without any replies.
- When the connection was lost during `update_cipher()`, the session could be resumed with a different cipher on each side
  and got no replies any more. It takes a new handshake then.
- A connection that the operating system gave up, because the server had stopped answering, ends with `UNAVAILABLE`. It said
  `DEADLINE_EXCEEDED: Connecting timed out`.
- After a failed handshake during a reconnect, or when the very first handshake was cut, the session came back without
  authentication and sent requests in plaintext.
- `wss://` lost a healthy connection when a large packet was being sent while the server was sending.
- `connect_with_resume` with `auto_reconnect` failed when the connection was lost during the resume.
- Keep-alive ended the connection while a slow `on_resumed` or `on_reauthenticate` was still running.
- A panic in a reconnect hook left the session reconnecting for ever, and one in `on_server_key_trusted` stopped the
  keep-alive.
- Packets sent just before the last `Session` was dropped could be lost, and with keep-alive the connection stayed open
  until the next ping.
- `disconnect()` did not end the pause of a request before its retry, which was then sent on the next connection.
- A second `connect()` that waited for a running one opened the connection again after `disconnect()`.
- `connect_with_resume()` could fail with `UNAVAILABLE` instead of `CANCELLED` when it was ended by `disconnect()`.
- When a connect was ended while the server was answering, its late answer could reach the next connect, which then failed
  as if the server had the wrong key.
- Dropping a subscription whose listener owned another subscription hung.
- A listener removed by an earlier listener was still called for the same event. In C, a callback could run after another
  one had destroyed the session.
- Every detached subscription, and so every session with a C callback, leaked a little memory.

## 0.3.0 - 2026-12-22

The first version of the client in Rust. It replaces the client written in C and targets **Nalix 14.4.5**.

### Breaking

- The C client in `clients/c` is gone. C programs use the C ABI in `nalix.h`, which is a different API.

### Added

- Sessions over `tcp://`, `ws://` and `wss://`: handshake, proof of work, resume, rekey, cipher update, ping, time sync,
  keep-alive and reconnects.
- Requests with retries, deadlines and the retry hints of the server.
- Streams, channels, and waiting for a packet, as in the C# SDK.
- Packet types generated by NxProto in the same calls as raw packets: `let reply: LoginReply = session.request(&login)?`.
- The C ABI, for every language that can call C.
- Releases with the library for Windows x64, and Linux and macOS on x64 and ARM64, and the crate `nalix-native` on crates.io.
