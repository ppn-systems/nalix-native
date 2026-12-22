/*
 * Uses the library through nalix.h only, as any foreign program would. Offline checks always run; with NALIX_INTEROP_TCP
 * and NALIX_INTEROP_WS set (tests/with-interop-host.sh) it also talks to a real Nalix host.
 */
#include "nalix.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define ECHO 0x7201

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

static void ignore_packet(const nalix_packet_t* packet, void* user_data) {
    (void)packet;
    (void)user_data;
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

static void offline(void) {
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
    CHECK(nalix_session_send(session, 1, NULL, 5, NULL) == NALIX_INVALID_ARGUMENT);
    CHECK(nalix_session_connect_with_resume(session, NULL) == NALIX_UNAVAILABLE);
    nalix_last_error(&error);
    CHECK(error.code == NALIX_UNAVAILABLE && error.message[0] != '\0');
    CHECK(nalix_session_state(session) == NALIX_STATE_TRANSIENT_FAILURE);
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
    int states[5] = {0};

    nalix_config_init(&config, url);
    CHECK(nalix_session_create(&config, &session) == NALIX_OK);
    CHECK(nalix_session_on_state(session, count_state, states) == NALIX_OK);
    CHECK(nalix_session_on_packet(session, ignore_packet, NULL) == NALIX_OK);
    CHECK(nalix_session_connect_with_resume(session, &resumed) == NALIX_OK && !resumed);
    CHECK(nalix_session_is_encrypted(session));
    CHECK(nalix_session_trusted_server_key(session, key));

    echo(session, 5);
    echo(session, 100000);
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
