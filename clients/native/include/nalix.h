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

/*
 * nalix_packet_t and nalix_error_t never change. Structs with a struct_size may get new members at their end; a program
 * built with an older header keeps working with a newer library, but not the other way round.
 */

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

/*
 * nalix_config_init(&config, url) fills in the defaults. The macro passes the size of the struct this header declares.
 * The function of the same name writes the struct of 0.3.0, for programs and bindings built then; new bindings call
 * nalix_config_init_sized().
 */
void nalix_config_init(nalix_config_t* config, const char* url);
void nalix_config_init_sized(nalix_config_t* config, size_t struct_size, const char* url);
#define nalix_config_init(config, url) nalix_config_init_sized((config), sizeof(nalix_config_t), (url))

nalix_status_t nalix_session_create(const nalix_config_t* config, nalix_session_t** out);

/*
 * Disconnects and frees the session; NULL is allowed. It waits for running callbacks, and none runs once it returns.
 * Called from a callback, it does not wait for that one, and no other callback starts. A callback must not call it while
 * another one waits for that callback. Threads of the library may still be ending, so do not unload the library.
 */
void nalix_session_destroy(nalix_session_t* session);

/*
 * Trusts a DER certificate for wss:// besides the public ones, from the next connection on. For a private authority or a
 * self-signed certificate. NALIX_INVALID_ARGUMENT when it is not one.
 */
nalix_status_t nalix_session_add_root_certificate(nalix_session_t* session, const uint8_t* certificate, size_t size);

/*
 * Connects and authenticates: resumes the session when there is one, otherwise runs the handshake. resumed may be NULL;
 * it receives false after a handshake, when the server does not know who you are.
 *
 * Requests of other threads wait meanwhile. When several threads call it, one authenticates, and to the others the
 * session counts as resumed. After it failed, requests fail until the session is authenticated: call it again, or
 * nalix_session_disconnect() to give up.
 */
nalix_status_t nalix_session_connect_with_resume(nalix_session_t* session, bool* resumed);

/* The two steps separately. server_public_key receives 32 bytes, or is NULL. */
nalix_status_t nalix_session_connect(nalix_session_t* session);
nalix_status_t nalix_session_handshake(nalix_session_t* session, uint8_t* server_public_key);

/*
 * Waits for a running auto-reconnect or nalix_session_connect_with_resume(), then reports whether requests can be sent. 0
 * waits without limit.
 */
nalix_status_t nalix_session_wait_until_ready(nalix_session_t* session, uint32_t timeout_ms);

/*
 * Closes the connection in an orderly way, within 2 seconds. Calls that wait on other threads, a connect among them, fail
 * with NALIX_CANCELLED. The session can connect and resume again.
 */
nalix_status_t nalix_session_disconnect(nalix_session_t* session);

int32_t nalix_session_state(const nalix_session_t* session); /* nalix_state */
bool nalix_session_is_encrypted(const nalix_session_t* session);

/* Copies the 32-byte key trusted on first use. Store it and pass it as server_public_key next time. */
bool nalix_session_trusted_server_key(const nalix_session_t* session, uint8_t* out);

nalix_status_t nalix_session_send(nalix_session_t* session, uint16_t opcode, const uint8_t* payload, size_t payload_len,
                                  uint16_t* sequence_id);

enum nalix_encrypt {
    NALIX_ENCRYPT_DEFAULT = 0, /* once the session has a key */
    NALIX_ENCRYPT_ALWAYS = 1,
    NALIX_ENCRYPT_NEVER = 2
};

/* Sends with a sequence id of your choice, for example that of a packet you answer; 0 takes a new one. */
nalix_status_t nalix_session_send_with(nalix_session_t* session, uint16_t opcode, const uint8_t* payload,
                                       size_t payload_len, uint16_t sequence_id, int32_t encrypt,
                                       uint16_t* sent_sequence_id);

/* Sends a packet and waits for its reply. Free the reply with nalix_packet_free(). */
nalix_status_t nalix_session_request(nalix_session_t* session, uint16_t opcode, const uint8_t* payload,
                                     size_t payload_len, uint32_t timeout_ms, nalix_packet_t* reply);

/*
 * Ends requests from another thread: pass it in the options of a request, and nalix_cancel_token_cancel() makes that
 * return NALIX_CANCELLED at once, also while it pauses before a retry or waits for a reconnect. The session and its other
 * calls go on. A token can serve several requests. It stays cancelled, so take a new one for the next request.
 *
 * It may be destroyed when no call uses it any more. Do not cancel from a signal handler. A stream or channel is ended
 * by nalix_stream_cancel(), and a connect by nalix_session_disconnect().
 */
typedef struct nalix_cancel_token nalix_cancel_token_t;
nalix_status_t nalix_cancel_token_create(nalix_cancel_token_t** out);
void nalix_cancel_token_cancel(nalix_cancel_token_t* token);
void nalix_cancel_token_destroy(nalix_cancel_token_t* token);

/* Zero it and set struct_size: 0 stands for the default of each member. */
typedef struct nalix_request_options {
    size_t struct_size;          /* sizeof(nalix_request_options_t) */
    uint32_t timeout_ms;         /* for one attempt */
    uint32_t retry_count;        /* extra attempts after one that timed out; only for requests that may be repeated */
    uint32_t retry_delay_ms;     /* before the first retry; doubles for each further one */
    uint32_t max_retry_after_ms; /* cap on the wait a rejection asks for; 0: 30000 */
    uint32_t deadline_ms;        /* for all attempts and waits together; 0: none */
    int32_t encrypt;             /* nalix_encrypt */
    bool retry_on_rejection;     /* also retry when the server rejects the request and advises to */
    const nalix_cancel_token_t* cancel; /* ends the request from another thread; may be NULL */
} nalix_request_options_t;

/* options may be NULL. */
nalix_status_t nalix_session_request_with(nalix_session_t* session, uint16_t opcode, const uint8_t* payload,
                                          size_t payload_len, const nalix_request_options_t* options,
                                          nalix_packet_t* reply);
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
 * stream is read by one thread at a time and may be closed before or after its session.
 */
typedef struct nalix_stream nalix_stream_t;
nalix_status_t nalix_session_stream(nalix_session_t* session, uint16_t opcode, const uint8_t* payload,
                                    size_t payload_len, uint32_t inactivity_timeout_ms, nalix_stream_t** out);
nalix_status_t nalix_stream_next(nalix_stream_t* stream, nalix_packet_t* packet);

/*
 * Waits at most timeout_ms; 0 only looks whether a packet is there. NALIX_DEADLINE_EXCEEDED means that none came in time:
 * the stream goes on and can be read again. inactivity_timeout_ms does not apply.
 */
nalix_status_t nalix_stream_next_timeout(nalix_stream_t* stream, uint32_t timeout_ms, nalix_packet_t* packet);

/*
 * Ends the stream from any thread, without closing it: a waiting nalix_stream_next() returns NALIX_CANCELLED, and the
 * session goes on. Close the stream only after this has returned.
 */
void nalix_stream_cancel(nalix_stream_t* stream);
void nalix_stream_close(nalix_stream_t* stream);

/*
 * Queues packets that answer no request, for reading on your own thread or in a game loop with the functions above. When
 * capacity packets are waiting the oldest is dropped; 0 sets no limit. A channel ends when the connection does: open it
 * again after a reconnect, for example in the callbacks of nalix_session_on_resumed() and _on_reauthenticate().
 */
#define NALIX_ANY_OPCODE 0xFFFFFFFFu
nalix_status_t nalix_session_channel(nalix_session_t* session, uint32_t opcode, size_t capacity, nalix_stream_t** out);

nalix_status_t nalix_session_ping(nalix_session_t* session, uint32_t timeout_ms, uint64_t* round_trip_us);
/* offset_ms: how far the server clock is ahead. */
nalix_status_t nalix_session_sync_time(nalix_session_t* session, uint32_t timeout_ms, double* offset_ms);
/*
 * Move to a new session key or to another cipher, NALIX_CIPHER_... What other threads send waits until the server has done
 * the same.
 */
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

/*
 * What to do during an automatic reconnect, once the connection is authenticated again and before on_ready. on_resumed
 * runs when the server still knew the session. on_reauthenticate runs after a full handshake: the server knows nothing of
 * the old session, so log in again there.
 *
 * They run on the thread of the reconnect. Requests they make go through, while those of other threads wait until they
 * have returned. Anything but NALIX_OK counts as a failed attempt, and the next one follows. There is one callback of
 * each kind; setting it again replaces it, NULL removes it.
 */
typedef nalix_status_t (*nalix_reconnect_callback)(nalix_session_t* session, void* user_data);
nalix_status_t nalix_session_on_resumed(nalix_session_t* session, nalix_reconnect_callback callback, void* user_data);
nalix_status_t nalix_session_on_reauthenticate(nalix_session_t* session, nalix_reconnect_callback callback,
                                               void* user_data);

#ifdef __cplusplus
}
#endif

#endif /* NALIX_H */
