# C guide

How to use the native client from C, and from every language that can call C: C++, Go, Swift, Kotlin, Python, game engines.
[`nalix.h`](../../clients/native/include/nalix.h) documents every function.

## Getting the library

Take `libnalix-<platform>.zip` for Windows x64, or Linux and macOS on x64 or ARM64, from the
[releases](https://github.com/ppn-systems/nalix-native/releases).

| Folder | Content |
| :--- | :--- |
| `include` | `nalix.h` |
| `lib` | The shared library (`libnalix.so`, `libnalix.dylib`) and the static one (`libnalix.a`); on Windows `nalix.dll.lib` to link with the DLL and `nalix.lib`, the static library |
| `bin` | `nalix.dll`, on Windows only |

With the shared library, on Linux and macOS:

```bash
cc app.c -Ilibnalix/include -Llibnalix/lib -lnalix -Wl,-rpath,"$PWD/libnalix/lib" -o app
```

The static library needs a few libraries of the system:

| | |
| :--- | :--- |
| Linux | `-lpthread -lm -ldl` |
| macOS | `-framework Security -framework CoreFoundation` |
| Windows | `ws2_32 ntdll userenv bcrypt advapi32 dbghelp` |

For any other platform, Android and iOS among them, build it with [Rust](https://rustup.rs). Add `--target` for a platform
other than your own:

```bash
cargo build --release --manifest-path clients/native/Cargo.toml
```

This gives `libnalix.so`, `libnalix.dylib` or `nalix.dll`, and a static library, in `clients/native/target/release`.

## Sessions

```c
#include "nalix.h"
#include <stdio.h>

void hello(const uint8_t *data, size_t size)
{
    nalix_config_t config;
    nalix_config_init(&config, "tcp://127.0.0.1:57206"); /* or ws://, wss:// */

    nalix_session_t *session;
    if (nalix_session_create(&config, &session) != NALIX_OK) return;

    nalix_packet_t reply;
    if (nalix_session_connect_with_resume(session, NULL) == NALIX_OK &&
        nalix_session_request(session, 0x0200, data, size, 0, &reply) == NALIX_OK) {
        printf("%zu bytes\n", reply.payload_len);
        nalix_packet_free(&reply);
    } else {
        nalix_error_t error;
        nalix_last_error(&error);
        fprintf(stderr, "%s: %s\n", nalix_status_name(error.code), error.message);
    }
    nalix_session_destroy(session);
}
```

Calls block and may be made from any thread. Callbacks run one at a time on a background thread of the session. A request
that many packets answer is read with `nalix_session_stream` and `nalix_stream_next`.

- `nalix_session_disconnect` ends every call that waits on another thread with `NALIX_CANCELLED`, a connect among them.
- `nalix_session_request_with` takes retries, a deadline and whether to encrypt. `nalix_session_send_with` sends one packet
  unencrypted, or with the sequence id of a packet it answers.
- While `nalix_session_connect_with_resume` runs, requests of other threads wait for it. After it failed, they fail with
  `NALIX_UNAVAILABLE` until the session is authenticated: call it again, or `nalix_session_disconnect` to give up.
- `nalix_last_error` is about the calling thread. In Go, call `runtime.LockOSThread` around a call and its error.
- Do not unload the library: threads of it may still be ending after `nalix_session_destroy`.

A program built with an older `nalix.h` works with a newer library, but not the other way round. Bindings that do not
compile the header call `nalix_config_init_sized` with the size of their own struct.

## Cancelling a request

A token ends requests from another thread, while the session and its other calls go on:

```c
#include "nalix.h"

/* Returns NALIX_CANCELLED at once when another thread calls nalix_cancel_token_cancel(token). */
nalix_status_t ask(nalix_session_t *session, const nalix_cancel_token_t *token, nalix_packet_t *reply)
{
    nalix_request_options_t options = {0};
    options.struct_size = sizeof options;
    options.cancel = token;
    return nalix_session_request_with(session, 0x0200, NULL, 0, &options, reply);
}
```

Make the token with `nalix_cancel_token_create`, and destroy it when no call uses it any more. It stays cancelled, so take
a new one for the next request. The server is not told: a request that has been sent may still be carried out.

## Reconnects

With `config.auto_reconnect` a lost connection is opened again and the session resumed. When the server does not know the
session any more, a handshake makes a new one, and the server has forgotten who you are. Log in again in the callback for
that case. It runs before the session counts as ready, and requests of other threads wait for it:

```c
#include "packets_client.h"

nalix_status_t log_in(nalix_session_t *session, void *user_data)
{
    (void)user_data;
    LoginRequest login;
    login_request_init(&login);
    login.user = text_of("ana");
    login.password = text_of("secret");

    nalix_packet_t received;
    nalix_status_t status = login_request_request(session, &login, 0, &received);
    if (status != NALIX_OK) return status; /* a failed attempt: the next one follows */

    LoginReply reply;
    status = login_reply_read(&reply, &received);
    nalix_packet_free(&received);
    if (status != NALIX_OK) return status;
    return reply.status == LOGIN_STATUS_ACCEPTED ? NALIX_OK : NALIX_UNAUTHENTICATED;
}

nalix_status_t set_up(nalix_session_t *session)
{
    return nalix_session_on_reauthenticate(session, log_in, NULL);
}
```

`nalix_session_on_resumed` is the same for a session that was resumed.

## Generated packets

Compile the two files NxProto generated, `packets.c` and `packets_client.c`, with your program. For every packet there are
functions that send and read it:

```c
#include "packets_client.h"
#include <stdio.h>

nalix_status_t chat(nalix_session_t *session)
{
    LoginRequest login;
    login_request_init(&login);
    login.user = text_of("ana"); /* uses the string, so do not free it */
    login.password = text_of("secret");

    nalix_packet_t received;
    nalix_status_t status = login_request_request(session, &login, 0, &received);
    if (status != NALIX_OK) return status;

    LoginReply reply;
    status = login_reply_read(&reply, &received);
    nalix_packet_free(&received);
    if (status != NALIX_OK) return status;
    if (reply.status != LOGIN_STATUS_ACCEPTED) return NALIX_UNAUTHENTICATED;

    char id[37];
    guid_format(reply.user_id, id);
    printf("signed in as %s\n", id);

    ChatMessage message;
    chat_message_init(&message);
    message.text = text_of("hello");
    message.sent_at = date_time_from_unix_ms(1700000000000);
    return chat_message_send(session, &message);
}
```

Pushes arrive in the callback of the session. `*_read` tells whether a packet is the one it reads:

```c
#include "packets_client.h"
#include <stdio.h>

void on_packet(const nalix_packet_t *received, void *user_data)
{
    (void)user_data;
    ChatMessage chat;
    if (chat_message_read(&chat, received) == NALIX_OK) {
        printf("%.*s\n", (int)chat.text.length, (const char *)chat.text.data);
        chat_message_free(&chat);
    }
}
```

Or they wait in a channel until your own thread or game loop reads them. A channel ends when the connection does; open it
again after a reconnect:

```c
#include "packets_client.h"

void on_packet(const nalix_packet_t *received, void *user_data); /* as above */

/* Opened with nalix_session_channel(session, NALIX_ANY_OPCODE, 1000, &pushes). Call it every frame. */
void read_pushes(nalix_stream_t *pushes)
{
    nalix_packet_t received;
    while (nalix_stream_next_timeout(pushes, 0, &received) == NALIX_OK) {
        on_packet(&received, NULL);
        nalix_packet_free(&received);
    }
}
```

Many packets that answer one request:

```c
#include "packets_client.h"
#include <stdio.h>

void print_history(nalix_session_t *session)
{
    HistoryQuery query;
    history_query_init(&query);
    query.limit = 50;

    nalix_stream_t *items;
    if (history_query_stream(session, &query, 0, &items) != NALIX_OK) return;

    HistoryItem item;
    bool last = false;
    while (!last && history_item_next(&item, items) == NALIX_OK) {
        printf("%.*s\n", (int)item.text.length, (const char *)item.text.data);
        last = item.is_end_of_stream;
        history_item_free(&item);
    }
    nalix_stream_close(items);
}
```

`nalix_stream_cancel` ends a stream or channel from another thread: a waiting `nalix_stream_next` returns
`NALIX_CANCELLED`, and the session goes on.

The session fills in the header, so flags and priority set in a packet are not sent.

## Server key

Pin the key of the server with `server_public_key` where you can. Otherwise the first key is trusted: store it from
`nalix_session_trusted_server_key` and pin it from then on.

## Certificates

For `wss://` the library trusts the public certificate authorities, not the store of the system. Add the certificate of a
private authority, or a self-signed one, in DER form before connecting:

```c
#include "nalix.h"

nalix_status_t trust(nalix_session_t *session, const uint8_t *certificate, size_t size)
{
    return nalix_session_add_root_certificate(session, certificate, size);
}
```

`openssl x509 -in ca.pem -outform der -out ca.der` converts a PEM file.
