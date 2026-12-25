/*
 * Uses the library through nalix.h only, as any foreign program would, and with the packets NxProto generates. Offline
 * checks always run; with NALIX_INTEROP_TCP and NALIX_INTEROP_WS set (tests/with-interop-host.sh) it also talks to a real
 * Nalix host.
 */
#include "nalix.h"
#include "packets_client.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define ECHO 0x7201
#define COUNT 0x7202

static int failures = 0;

#define CHECK(condition)                                                                       \
    do {                                                                                       \
        if (!(condition)) {                                                                    \
            nalix_error_t e;                                                                   \
            nalix_last_error(&e);                                                              \
            fprintf(stderr, "%s:%d: %s\n  last error: %s %s\n", __FILE__, __LINE__, #condition, \
                    nalix_status_name(e.code), e.message);                                     \
            failures++;                                                                        \
        }                                                                                      \
    } while (0)

static void count_state(int32_t state, void* user_data) {
    ((int*)user_data)[state]++;
}

static void count_disconnect(const nalix_error_t* error, void* user_data) {
    if (error->code == NALIX_CANCELLED) (*(int*)user_data)++;
}

static void ignore_packet(const nalix_packet_t* packet, void* user_data) {
    (void)packet;
    (void)user_data;
}

static nalix_status_t accept_reconnect(nalix_session_t* session, void* user_data) {
    (void)session;
    (void)user_data;
    return NALIX_OK;
}

/* Two callbacks of one event: the first destroys the session, so the second must not run. */
typedef struct {
    nalix_session_t* session;
    volatile int returned; /* the main thread has left the library */
    volatile int destroyed;
    volatile int late;
} teardown_t;

static void destroy_session(int32_t state, void* user_data) {
    teardown_t* teardown = user_data;
    if (state != NALIX_STATE_SHUTDOWN) return;
    while (!teardown->returned) {
    }
    nalix_session_destroy(teardown->session);
    teardown->destroyed = 1;
}

static void too_late(int32_t state, void* user_data) {
    if (state == NALIX_STATE_SHUTDOWN) ((teardown_t*)user_data)->late = 1;
}

static void echo(nalix_session_t* session, size_t size) {
    size_t total = size + 4;
    uint8_t* payload = malloc(total);
    size_t i;
    nalix_packet_t reply;
    for (i = 0; i < 4; i++) payload[i] = (uint8_t)(size >> (8 * i));
    for (i = 4; i < total; i++) payload[i] = (uint8_t)(i * 2654435761u >> 13);
    CHECK(nalix_session_request(session, ECHO, payload, total, 0, &reply) == NALIX_OK);
    CHECK(reply.opcode == ECHO && reply.payload_len == total && memcmp(reply.payload, payload, total) == 0);
    nalix_packet_free(&reply);
    nalix_packet_free(&reply);
    free(payload);
}

/* The host answers with `n` packets: int32 number, bool last. */
static void stream(nalix_session_t* session, uint8_t n) {
    uint8_t payload[5] = {0};
    nalix_stream_t* items = NULL;
    nalix_packet_t packet;
    uint8_t seen = 0;
    bool last = false;
    payload[0] = n;
    CHECK(nalix_session_stream(session, COUNT, payload, sizeof payload, 5000, &items) == NALIX_OK);
    while (!last && nalix_stream_next(items, &packet) == NALIX_OK) {
        CHECK(packet.payload_len == 5 && packet.payload[0] == seen);
        seen++;
        last = packet.payload[4] == 1;
        nalix_packet_free(&packet);
    }
    CHECK(last && seen == n);
    nalix_stream_close(items);

    CHECK(nalix_session_stream(session, 0x7F00, NULL, 0, 200, &items) == NALIX_OK);
    CHECK(nalix_stream_next(items, &packet) != NALIX_OK && packet.payload_len == 0);
    CHECK(nalix_stream_next(items, &packet) == NALIX_FAILED_PRECONDITION);
    nalix_stream_close(items);
}

/* The same with generated packets. */
static void typed(nalix_session_t* session) {
    uint8_t data[2000];
    EchoPacket echo, echoed;
    CountPacket count, item;
    nalix_packet_t reply;
    nalix_stream_t* items = NULL;
    int32_t seen = 0;
    bool last = false;

    memset(data, 7, sizeof data);
    echo_packet_init(&echo);
    echo.data.count = sizeof data;
    echo.data.data = data;
    CHECK(echo_packet_send(session, &echo) == NALIX_OK);
    CHECK(echo_packet_request(session, &echo, 0, &reply) == NALIX_OK);
    CHECK(count_packet_read(&item, &reply) == NALIX_INVALID_ARGUMENT);
    CHECK(echo_packet_read(&echoed, &reply) == NALIX_OK);
    CHECK(echoed.data.count == echo.data.count && memcmp(echoed.data.data, data, sizeof data) == 0);
    echo_packet_free(&echoed);
    reply.payload_len = 100;
    CHECK(echo_packet_read(&echoed, &reply) == NALIX_DATA_LOSS && echoed.data.data == NULL);
    nalix_packet_free(&reply);

    count_packet_init(&count);
    count.value = 50;
    CHECK(count_packet_stream(session, &count, 5000, &items) == NALIX_OK);
    while (!last && count_packet_next(&item, items) == NALIX_OK) {
        CHECK(item.value == seen);
        seen++;
        last = item.is_end_of_stream != 0;
    }
    CHECK(last && seen == 50);
    nalix_stream_close(items);
}

/* And with the calls made from an interface with [RpcService]. */
static void services(nalix_session_t* session) {
    uint8_t data[] = {1, 2, 3};
    EchoPacket echo, reply;
    CountPacket count, item;
    nalix_stream_t* items = NULL;
    int32_t seen = 0;
    bool last = false;

    echo_packet_init(&echo);
    echo.data.data = data;
    echo.data.count = sizeof data;
    CHECK(interop_client_echo(session, &echo, 0, &reply) == NALIX_OK);
    CHECK(reply.data.count == sizeof data && memcmp(reply.data.data, data, sizeof data) == 0);
    echo_packet_free(&reply);
    CHECK(interop_client_echo(session, &echo, 0, NULL) == NALIX_INVALID_ARGUMENT);
    reply = echo; /* the reply may take the place of the message */
    CHECK(interop_client_echo(session, &reply, 0, &reply) == NALIX_OK);
    CHECK(reply.data.count == sizeof data && reply.data.data != data);
    echo_packet_free(&reply);
    CHECK(interop_client_post(session, &echo) == NALIX_OK);

    count_packet_init(&count);
    count.value = 3;
    CHECK(interop_client_count(session, &count, 5000, &items) == NALIX_OK);
    while (!last && count_packet_next(&item, items) == NALIX_OK) {
        CHECK(item.value == seen);
        seen++;
        last = item.is_end_of_stream != 0;
    }
    CHECK(last && seen == 3);
    nalix_stream_close(items);
}

/* A struct of the size this program knows is neither overrun nor read beyond. */
static void struct_sizes(void) {
    struct {
        nalix_config_t config;
        uint8_t after[64];
    } guarded;
    nalix_session_t* session = NULL;
    nalix_request_options_t options = {0};
    size_t i, size;
    int old;
    options.struct_size = sizeof options;
    for (old = 0; old < 2; old++) {
        memset(&guarded, 0xAA, sizeof guarded);
        if (old) {
            (nalix_config_init)(&guarded.config, "tcp://127.0.0.1:1"); /* the function, as in 0.3.0 */
        } else {
            nalix_config_init(&guarded.config, "tcp://127.0.0.1:1");
        }
        size = guarded.config.struct_size;
        CHECK(old ? size <= sizeof guarded.config : size == sizeof guarded.config);
        for (i = 0; i < sizeof guarded.after; i++) CHECK(guarded.after[i] == 0xAA);
        CHECK(nalix_session_create(&guarded.config, &session) == NALIX_OK);
        CHECK(nalix_session_request_with(session, 1, NULL, 0, NULL, NULL) == NALIX_UNAVAILABLE);
        CHECK(nalix_session_request_with(session, 1, NULL, 0, &options, NULL) == NALIX_UNAVAILABLE);
        nalix_session_destroy(session);
    }
    guarded.config.struct_size = sizeof guarded.config + 8;
    CHECK(nalix_session_create(&guarded.config, &session) == NALIX_INVALID_ARGUMENT && session == NULL);
}

static void cancel_tokens(void) {
    nalix_config_t config;
    nalix_session_t* session = NULL;
    nalix_cancel_token_t* token = NULL;
    nalix_request_options_t options = {0};
    nalix_packet_t reply;

    nalix_config_init(&config, "tcp://127.0.0.1:1");
    CHECK(nalix_session_create(&config, &session) == NALIX_OK);
    CHECK(nalix_cancel_token_create(NULL) == NALIX_INVALID_ARGUMENT);
    CHECK(nalix_cancel_token_create(&token) == NALIX_OK && token != NULL);
    options.struct_size = sizeof options;
    options.cancel = token;
    CHECK(nalix_session_request_with(session, 1, NULL, 0, &options, &reply) == NALIX_UNAVAILABLE);
    nalix_cancel_token_cancel(token);
    CHECK(nalix_session_request_with(session, 1, NULL, 0, &options, &reply) == NALIX_CANCELLED && reply.payload_len == 0);
    nalix_cancel_token_destroy(token);
    nalix_cancel_token_cancel(NULL);
    nalix_cancel_token_destroy(NULL);
    nalix_session_destroy(session);
}

static void channels_and_callbacks(void) {
    nalix_config_t config;
    nalix_session_t* session = NULL;
    nalix_stream_t* pushes = NULL;
    nalix_packet_t packet;
    teardown_t teardown = {NULL, 0, 0, 0};
    int waits = 0;

    nalix_config_init(&config, "tcp://127.0.0.1:1");
    CHECK(nalix_session_create(&config, &session) == NALIX_OK);
    CHECK(nalix_session_create(&config, &teardown.session) == NALIX_OK);
    CHECK(nalix_session_on_resumed(session, accept_reconnect, NULL) == NALIX_OK);
    CHECK(nalix_session_on_reauthenticate(session, accept_reconnect, NULL) == NALIX_OK);
    CHECK(nalix_session_on_reauthenticate(session, NULL, NULL) == NALIX_OK);
    CHECK(nalix_session_add_root_certificate(session, (const uint8_t*)"no", 2) == NALIX_INVALID_ARGUMENT);
    CHECK(nalix_session_send_with(session, 1, NULL, 0, 7, NALIX_ENCRYPT_NEVER, NULL) == NALIX_UNAVAILABLE);
    CHECK(nalix_session_channel(session, 0x10000, 0, &pushes) == NALIX_INVALID_ARGUMENT && pushes == NULL);
    CHECK(nalix_session_channel(session, NALIX_ANY_OPCODE, 10, &pushes) == NALIX_OK);
    CHECK(nalix_stream_next_timeout(pushes, 0, &packet) == NALIX_DEADLINE_EXCEEDED && packet.payload_len == 0);

    CHECK(nalix_session_on_state(teardown.session, destroy_session, &teardown) == NALIX_OK);
    CHECK(nalix_session_on_state(teardown.session, too_late, &teardown) == NALIX_OK);
    CHECK(nalix_session_disconnect(teardown.session) == NALIX_OK);
    teardown.returned = 1;
    /* The channel stays empty, so reading it is a portable way to wait. */
    while (!teardown.destroyed && waits++ < 100) {
        CHECK(nalix_stream_next_timeout(pushes, 50, &packet) == NALIX_DEADLINE_EXCEEDED);
    }
    CHECK(nalix_stream_next_timeout(pushes, 50, &packet) == NALIX_DEADLINE_EXCEEDED);
    CHECK(teardown.destroyed && !teardown.late);

    nalix_stream_cancel(pushes);
    CHECK(nalix_stream_next(pushes, &packet) == NALIX_CANCELLED);
    CHECK(nalix_stream_next(pushes, &packet) == NALIX_FAILED_PRECONDITION);
    nalix_session_destroy(session);
    nalix_stream_close(pushes);
}

static void offline(void) {
    nalix_stream_t* items = NULL;
    nalix_config_t config;
    nalix_session_t* session = NULL;
    nalix_error_t error;
    int states[5] = {0};

    CHECK(strcmp(nalix_target_version(), "14.4.5") == 0);
    CHECK(nalix_session_connect(NULL) == NALIX_INVALID_ARGUMENT);
    memset(&config, 0, sizeof config);
    CHECK(nalix_session_create(&config, &session) == NALIX_INVALID_ARGUMENT && session == NULL);
    nalix_config_init(&config, NULL);
    CHECK(nalix_session_create(&config, &session) == NALIX_INVALID_ARGUMENT);

    nalix_config_init(&config, "tcp://127.0.0.1:1");
    CHECK(config.struct_size == sizeof config && config.allow_tofu && !config.auto_reconnect);
    CHECK(config.max_message_size == 1024 * 1024 && config.keep_alive_miss_threshold == 3);
    CHECK(nalix_session_create(&config, &session) == NALIX_OK);
    CHECK(nalix_session_on_state(session, count_state, states) == NALIX_OK);
    CHECK(nalix_session_on_packet(session, NULL, NULL) == NALIX_INVALID_ARGUMENT);
    CHECK(nalix_session_send(session, 1, NULL, 0, NULL) == NALIX_UNAVAILABLE);
    CHECK(nalix_session_stream(session, 1, NULL, 0, 0, &items) == NALIX_UNAVAILABLE && items == NULL);
    CHECK(nalix_stream_next(NULL, NULL) == NALIX_INVALID_ARGUMENT);
    nalix_stream_close(NULL);
    CHECK(strcmp(config.subprotocol, "nalix.v1") == 0);
    CHECK(nalix_session_send(session, 1, NULL, 5, NULL) == NALIX_INVALID_ARGUMENT);
    CHECK(nalix_session_connect_with_resume(session, NULL) == NALIX_UNAVAILABLE);
    nalix_last_error(&error);
    CHECK(error.code == NALIX_UNAVAILABLE && error.message[0] != '\0');
    CHECK(nalix_session_state(session) == NALIX_STATE_TRANSIENT_FAILURE);

    {
        EchoPacket echo;
        nalix_packet_t reply;
        echo_packet_init(&echo);
        CHECK(echo_packet_send(session, &echo) == NALIX_UNAVAILABLE);
        CHECK(echo_packet_request(session, &echo, 10, &reply) == NALIX_UNAVAILABLE && reply.payload_len == 0);
        CHECK(echo_packet_stream(session, &echo, 0, &items) == NALIX_UNAVAILABLE && items == NULL);
        CHECK(echo_packet_next(&echo, NULL) == NALIX_INVALID_ARGUMENT);
        echo.data.count = 5; /* but no data */
        CHECK(echo_packet_send(session, &echo) == NALIX_INVALID_ARGUMENT);
        CHECK(echo_packet_send(session, NULL) == NALIX_INVALID_ARGUMENT);
    }
    nalix_session_destroy(session);
    nalix_session_destroy(NULL);
}

static void online(const char* url) {
    nalix_config_t config;
    nalix_session_t* session = NULL;
    nalix_packet_t reply;
    uint8_t key[32], pinned[32];
    uint64_t round_trip = 0;
    double offset = 1e9;
    bool resumed = true;
    int disconnects = 0;
    int states[5] = {0};

    nalix_config_init(&config, url);
    CHECK(nalix_session_create(&config, &session) == NALIX_OK);
    CHECK(nalix_session_on_state(session, count_state, states) == NALIX_OK);
    CHECK(nalix_session_on_packet(session, ignore_packet, NULL) == NALIX_OK);
    CHECK(nalix_session_on_disconnected(session, count_disconnect, &disconnects) == NALIX_OK);
    CHECK(nalix_session_connect_with_resume(session, &resumed) == NALIX_OK && !resumed);
    CHECK(nalix_session_is_encrypted(session));
    CHECK(nalix_session_trusted_server_key(session, key));

    echo(session, 5);
    echo(session, 100000);
    stream(session, 1);
    stream(session, 100);
    typed(session);
    services(session);
    CHECK(nalix_session_ping(session, 0, &round_trip) == NALIX_OK && round_trip > 0);
    CHECK(nalix_session_sync_time(session, 0, &offset) == NALIX_OK && offset < 5000 && offset > -5000);
    CHECK(nalix_session_rekey(session, 0) == NALIX_OK);
    CHECK(nalix_session_update_cipher(session, NALIX_CIPHER_SALSA20_POLY1305, 0) == NALIX_OK);
    echo(session, 5);
    CHECK(nalix_session_request(session, 0x7F00, NULL, 0, 200, &reply) != NALIX_OK && reply.payload_len == 0);

    CHECK(nalix_session_disconnect(session) == NALIX_OK);
    CHECK(nalix_session_connect_with_resume(session, &resumed) == NALIX_OK);
    echo(session, 5);
    nalix_session_destroy(session);
    CHECK(states[NALIX_STATE_READY] == 2);
    CHECK(disconnects >= 1);
    CHECK(states[NALIX_STATE_SHUTDOWN] >= 1);

    /* A pinned key: the right one works, a wrong one is refused. */
    memcpy(pinned, key, sizeof key);
    config.server_public_key = pinned;
    config.allow_tofu = false;
    CHECK(nalix_session_create(&config, &session) == NALIX_OK);
    CHECK(nalix_session_connect(session) == NALIX_OK);
    CHECK(nalix_session_handshake(session, key) == NALIX_OK && memcmp(key, pinned, sizeof key) == 0);
    nalix_session_destroy(session);
    memset(pinned, 9, sizeof pinned);
    CHECK(nalix_session_create(&config, &session) == NALIX_OK);
    CHECK(nalix_session_connect_with_resume(session, NULL) == NALIX_UNAUTHENTICATED);
    nalix_session_destroy(session);
}

int main(void) {
    const char* names[] = {"NALIX_INTEROP_TCP", "NALIX_INTEROP_WS"};
    size_t i;
    offline();
    struct_sizes();
    cancel_tokens();
    channels_and_callbacks();
    for (i = 0; i < 2; i++) {
        const char* url = getenv(names[i]);
        if (url) {
            online(url);
            printf("%s: done\n", url);
        }
    }
    printf("%s\n", failures ? "FAILED" : "OK");
    return failures != 0;
}
