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

The session fills in the header, so flags and priority set in a packet are not sent.

## Server key

Pin the key of the server with `server_public_key` where you can. Otherwise the first key is trusted: store it from
`nalix_session_trusted_server_key` and pin it from then on.
