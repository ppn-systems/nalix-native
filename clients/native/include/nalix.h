/*
 * Nalix client core: C ABI (Nalix 14.4.5 wire protocol).
 *
 * Link libnalix (.so / .dylib / .dll, or the static library). The same library is built for every platform; use it
 * from C, C++, Go, Swift, Kotlin/JNI, Python, C# P/Invoke or a game engine.
 *
 *   nalix_config_t config;
 *   nalix_config_init(&config, "wss://example.com/ws/");
 *   nalix_session_t* session;
 *   if (nalix_session_create(&config, &session) == NALIX_OK &&
 *       nalix_session_connect_with_resume(session, NULL) == NALIX_OK) {
 *       nalix_packet_t reply;
 *       if (nalix_session_request(session, 0x0200, data, size, 0, &reply) == NALIX_OK) {
 *           use(reply.payload, reply.payload_len);
 *           nalix_packet_free(&reply);
 *       }
 *   }
 *   nalix_session_destroy(session);
 *
 * Functions returning nalix_status_t give details of a failure through nalix_last_error(). Calls block and may be made
 * from any thread. A timeout of 0 means the default.
 */
#ifndef NALIX_H
#define NALIX_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum nalix_status {
    NALIX_OK = 0,
    NALIX_CANCELLED = 1,
    NALIX_UNKNOWN = 2,
    NALIX_INVALID_ARGUMENT = 3,
    NALIX_DEADLINE_EXCEEDED = 4,
    NALIX_NOT_FOUND = 5,
    NALIX_ALREADY_EXISTS = 6,
    NALIX_PERMISSION_DENIED = 7,
    NALIX_RESOURCE_EXHAUSTED = 8,
    NALIX_FAILED_PRECONDITION = 9,
    NALIX_ABORTED = 10,
    NALIX_OUT_OF_RANGE = 11,
    NALIX_UNIMPLEMENTED = 12,
    NALIX_INTERNAL = 13,
    NALIX_UNAVAILABLE = 14,
    NALIX_DATA_LOSS = 15,
    NALIX_UNAUTHENTICATED = 16
};
typedef int32_t nalix_status_t;

enum nalix_state {
    NALIX_STATE_IDLE = 0,
    NALIX_STATE_CONNECTING = 1,
    NALIX_STATE_READY = 2,             /* the transport is open */
    NALIX_STATE_TRANSIENT_FAILURE = 3, /* connecting failed or the connection was lost */
    NALIX_STATE_SHUTDOWN = 4           /* disconnected on request */
};

#define NALIX_CIPHER_SALSA20_POLY1305 7
#define NALIX_CIPHER_CHACHA20_POLY1305 8

typedef struct nalix_session nalix_session_t;

/* Set up with nalix_config_init(), then change what you need. Pointers are only read by nalix_session_create(). */
typedef struct nalix_config {
    size_t struct_size;               /* set by nalix_config_init() */
    const char* url;                  /* wss://host[:port]/path, ws://host[:port]/path or tcp://host:port */
    const uint8_t* server_public_key; /* 32 bytes, or NULL to trust the key on first use */
    const char* subprotocol;          /* WebSocket subprotocol, "nalix.v1" by default; NULL for none */
    size_t max_message_size;
    size_t compression_threshold;
    uint32_t connect_timeout_ms;
    uint32_t request_timeout_ms;
    uint32_t resume_timeout_ms;
    uint32_t reconnect_interval_ms;
    uint32_t max_reconnect_delay_ms;
    uint32_t max_reconnect_attempts;  /* 0: no limit */
    uint32_t keep_alive_interval_ms;  /* 0: off */
    uint32_t keep_alive_timeout_ms;
    uint32_t keep_alive_miss_threshold;
    bool allow_tofu;
    bool compression_enabled;
    bool resume_enabled;
    bool resume_fallback_to_handshake;
    bool auto_reconnect;
} nalix_config_t;

typedef struct nalix_packet {
    uint16_t opcode;
    uint16_t sequence_id;
    uint8_t flags;
    uint8_t priority;
    const uint8_t* payload; /* may be non-NULL when payload_len is 0 */
    size_t payload_len;
    void* owner;            /* internal */
} nalix_packet_t;

typedef struct nalix_error {
    nalix_status_t code;
    uint16_t reason;         /* Nalix ProtocolReason, 0 when unknown */
    uint16_t credit;         /* request credit left, when the server rejected a request */
    uint32_t retry_after_ms; /* wait the server asked for, 0 when none */
    uint16_t close_code;     /* WebSocket close code, 0 when the connection was not closed by the peer */
    uint8_t advice;          /* Nalix ProtocolAdvice, 0 when none */
    bool transient;
    char message[256];
} nalix_error_t;

const char* nalix_version(void);
const char* nalix_target_version(void);
const char* nalix_status_name(nalix_status_t code);

/* Details of the last failed call on this thread. */
void nalix_last_error(nalix_error_t* out);

void nalix_config_init(nalix_config_t* config, const char* url);

nalix_status_t nalix_session_create(const nalix_config_t* config, nalix_session_t** out);

/* Disconnects and frees the session; NULL is allowed. No callback runs once this returns, unless it is called from one. */
void nalix_session_destroy(nalix_session_t* session);

/* Connects and authenticates: resumes the session when there is one, otherwise runs the handshake. */
nalix_status_t nalix_session_connect_with_resume(nalix_session_t* session, bool* resumed);

/* The two steps separately. server_public_key receives 32 bytes, or is NULL. */
nalix_status_t nalix_session_connect(nalix_session_t* session);
nalix_status_t nalix_session_handshake(nalix_session_t* session, uint8_t* server_public_key);

/* Waits for a running auto-reconnect, then reports whether the session is connected. 0 waits without limit. */
nalix_status_t nalix_session_wait_until_ready(nalix_session_t* session, uint32_t timeout_ms);

/* Closes the connection in an orderly way, within 2 seconds. The session can connect and resume again. */
nalix_status_t nalix_session_disconnect(nalix_session_t* session);

int32_t nalix_session_state(const nalix_session_t* session); /* nalix_state */
bool nalix_session_is_encrypted(const nalix_session_t* session);

/* Copies the 32-byte key trusted on first use. Store it and pass it as server_public_key next time. */
bool nalix_session_trusted_server_key(const nalix_session_t* session, uint8_t* out);

nalix_status_t nalix_session_send(nalix_session_t* session, uint16_t opcode, const uint8_t* payload, size_t payload_len,
                                  uint16_t* sequence_id);

/* Sends a packet and waits for its reply. Free the reply with nalix_packet_free(). */
nalix_status_t nalix_session_request(nalix_session_t* session, uint16_t opcode, const uint8_t* payload,
                                     size_t payload_len, uint32_t timeout_ms, nalix_packet_t* reply);
void nalix_packet_free(nalix_packet_t* packet);

/*
 * A request that many packets answer:
 *
 *   nalix_stream_t* stream;
 *   nalix_session_stream(session, 0x0210, data, size, 10000, &stream);
 *   while (nalix_stream_next(stream, &packet) == NALIX_OK) {
 *       bool last = read_item(&packet);
 *       nalix_packet_free(&packet);
 *       if (last) break;
 *   }
 *   nalix_stream_close(stream);
 *
 * nalix_stream_next() waits for a packet, at most inactivity_timeout_ms when that is not 0, and fails with the reason
 * when the server rejects the request or the connection ends. Your protocol says which packet is the last one. A
 * stream is used by one thread at a time and may be closed before or after its session.
 */
typedef struct nalix_stream nalix_stream_t;
nalix_status_t nalix_session_stream(nalix_session_t* session, uint16_t opcode, const uint8_t* payload,
                                    size_t payload_len, uint32_t inactivity_timeout_ms, nalix_stream_t** out);
nalix_status_t nalix_stream_next(nalix_stream_t* stream, nalix_packet_t* packet);
void nalix_stream_close(nalix_stream_t* stream);

nalix_status_t nalix_session_ping(nalix_session_t* session, uint32_t timeout_ms, uint64_t* round_trip_us);
/* offset_ms: how far the server clock is ahead. */
nalix_status_t nalix_session_sync_time(nalix_session_t* session, uint32_t timeout_ms, double* offset_ms);
nalix_status_t nalix_session_rekey(nalix_session_t* session, uint32_t timeout_ms);
nalix_status_t nalix_session_update_cipher(nalix_session_t* session, uint8_t suite, uint32_t timeout_ms);

/*
 * Callbacks run one at a time on a background thread of the session. They may block and call this library. Their
 * arguments are valid until they return. Every call adds a callback; all stay until the session is destroyed.
 */
typedef void (*nalix_packet_callback)(const nalix_packet_t* packet, void* user_data);
typedef void (*nalix_state_callback)(int32_t state, void* user_data);
typedef void (*nalix_error_callback)(const nalix_error_t* error, void* user_data);
typedef void (*nalix_ready_callback)(void* user_data);

/* Packets that answer no request. */
nalix_status_t nalix_session_on_packet(nalix_session_t* session, nalix_packet_callback callback, void* user_data);
nalix_status_t nalix_session_on_state(nalix_session_t* session, nalix_state_callback callback, void* user_data);
/* A connection ended, with the reason; NALIX_CANCELLED when it was asked for. */
nalix_status_t nalix_session_on_disconnected(nalix_session_t* session, nalix_error_callback callback, void* user_data);
/* Inbound frames that were dropped: undecodable or replayed. */
nalix_status_t nalix_session_on_error(nalix_session_t* session, nalix_error_callback callback, void* user_data);
/* The session became authenticated: by handshake, resume or a completed reconnect. */
nalix_status_t nalix_session_on_ready(nalix_session_t* session, nalix_ready_callback callback, void* user_data);

#ifdef __cplusplus
}
#endif

#endif /* NALIX_H */
