# C guide

How to use the native client from C, and from every language that can call C: C++, Go, Swift, Kotlin, Python, game engines.
[`nalix.h`](../../clients/native/include/nalix.h) documents every function.

## Building the library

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

Generated code includes the 6-byte header, a session wants the payload after it:

```c
#include "nalix.h"
#include "packets.h"

nalix_status_t send_chat(nalix_session_t *session, const ChatMessage *chat)
{
    uint8_t buffer[1024];
    size_t size = chat_message_encode(chat, buffer, sizeof(buffer));
    if (size == 0) return NALIX_INVALID_ARGUMENT;
    return nalix_session_send(session, CHAT_MESSAGE_OPCODE, buffer + PACKET_HEADER_SIZE, size - PACKET_HEADER_SIZE, NULL);
}
```

To read a packet, put a header in front of its payload again:

```c
#include "nalix.h"
#include "packets.h"
#include <stdlib.h>

bool read_chat(const nalix_packet_t *packet, ChatMessage *chat)
{
    size_t size = PACKET_HEADER_SIZE + packet->payload_len;
    uint8_t *buffer = malloc(size);
    if (!buffer) return false;

    PacketHeader header = { packet->opcode, packet->flags, packet->priority, packet->sequence_id };
    packet_header_encode(&header, buffer, size);
    if (packet->payload_len > 0) memcpy(buffer + PACKET_HEADER_SIZE, packet->payload, packet->payload_len);

    bool ok = chat_message_decode(chat, buffer, size) > 0; /* later: chat_message_free(chat) */
    free(buffer);
    return ok;
}
```

## Server key

Pin the key of the server with `server_public_key` where you can. Otherwise the first key is trusted: store it from
`nalix_session_trusted_server_key` and pin it from then on.
