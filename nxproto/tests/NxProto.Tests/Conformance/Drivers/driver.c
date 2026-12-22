// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

#include "packets.h"
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>

static void print_text(const Text* s)
{
    if (s->length > 0) printf("%.*s", (int)s->length, (const char*)s->data);
}

/* An exact copy on the heap, so that the sanitizer sees every read behind the end. */
static size_t decode_copy(const uint8_t* data, size_t size)
{
    uint8_t* copy = (uint8_t*)malloc(size ? size : 1);
    memcpy(copy, data, size);
    AllTypes pkt;
    size_t used = all_types_decode(&pkt, copy, size);
    if (used > 0) all_types_free(&pkt);
    free(copy);
    return used;
}

int main(int argc, char** argv)
{
    if (argc != 2) return 2;
    size_t size = strlen(argv[1]) / 2;
    uint8_t* data = (uint8_t*)malloc(size);
    for (size_t i = 0; i < size; i++) {
        unsigned value;
        sscanf(argv[1] + 2 * i, "%2x", &value);
        data[i] = (uint8_t)value;
    }

    AllTypes pkt;
    if (all_types_decode(&pkt, data, size) != size) return 3;
    printf("i32=%" PRId32 "\nu64=%" PRIu64 "\nf32=%g\nf64=%g\ntext=", pkt.i32, pkt.u64, (double)pkt.f32, pkt.f64);
    print_text(&pkt.text);
    printf("\nmaybe=");
    if (pkt.has_maybe) printf("%" PRId32, pkt.maybe); else printf("null");
    printf("\nmaybe_not=");
    if (pkt.has_maybe_not) printf("%g", (double)pkt.maybe_not); else printf("null");
    printf("\nnumbers=");
    for (int32_t i = 0; i < pkt.numbers.count; i++) printf("%s%" PRId32, i ? "," : "", pkt.numbers.data[i]);
    printf("\nwords=");
    for (int32_t i = 0; i < pkt.words.count; i++) { printf("%s", i ? "," : ""); print_text(&pkt.words.data[i]); }
    printf("\nlast=%u\n", (unsigned)pkt.last);

    uint8_t* again = (uint8_t*)malloc(size);
    if (all_types_encode(&pkt, again, size) != size) return 4;
    for (size_t i = 0; i < size; i++) printf("%02X", again[i]);
    printf("\n");
    free(again);
    all_types_free(&pkt);

    for (size_t i = 0; i < size; i++) {
        if (decode_copy(data, i) != 0) return 5;
        uint8_t original = data[i];
        const uint8_t damages[] = { 0x00, 0x7F, 0x80, 0xFF, (uint8_t)(original + 1) };
        for (size_t d = 0; d < sizeof(damages); d++) {
            data[i] = damages[d];
            (void)decode_copy(data, size);
        }
        data[i] = original;
    }
    free(data);
    return 0;
}
