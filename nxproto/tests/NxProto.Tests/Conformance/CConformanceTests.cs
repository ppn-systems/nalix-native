// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;
using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;
using NxProto.Infrastructure.Generators.C;
using NxProto.Tests.Conformance.Drivers;
using NxProto.Tests.Infrastructure;
using Xunit;

namespace NxProto.Tests.Conformance;

public sealed class CConformanceTests : WireConformance
{
    [Fact]
    public async Task Codecs_AgreeWithNalix()
    {
        List<PacketType> types = await GenerateAsync("c");
        await File.WriteAllTextAsync(Path.Combine(Folder, "driver.c"), CDriver.Create(SchemasOf(types)));
        await File.WriteAllTextAsync(Path.Combine(Folder, "header.cpp"), "#include \"include/packets.h\"\n");
        string[] options = ["-std=c99", "-Wall", "-Wextra", "-Werror", "-g", "-fsanitize=address,undefined", "-fno-sanitize-recover=all", "-Iinclude"];
        _ = await Task.WhenAll(
            RunAsync("gcc", [.. options, "src/packets.c", "driver.c", "-o", "driver"]),
            RunAsync("gcc", [.. options, "-U__SIZEOF_INT128__", "src/packets.c", "driver.c", "-o", "driver32"]),
            RunAsync("gcc", [.. options, "src/packets.c", "tests/packets_test.c", "-o", "packets_test"]),
            RunAsync("gcc", ["-pedantic", .. options, "-I" + ClientHeaders, "-fsyntax-only", "src/packets_client.c"]),
            RunAsync("g++", ["-Wall", "-Wextra", "-Werror", "-fsyntax-only", "header.cpp"]));

        _ = await RunAsync(Path.Combine(Folder, "packets_test"), []);
        await CheckAsync(types, hasNull: true, Path.Combine(Folder, "driver"));

        // Compilers for 32-bit targets have no 128-bit integers, so other code reads and writes those there.
        await CheckAsync(types, hasNull: true, Path.Combine(Folder, "driver32"));
    }

    [Fact]
    public async Task TheClient_RefusesWhatFollowsAPacket()
    {
        PacketSchema note = Packets.Create("Note", 1, ("Text", new WireType.Text()));
        PacketSchema flat = Packets.Create("Flat", 2, ("Id", Packets.Int32));
        foreach (GeneratedFile file in new CCodecGenerator().Generate([note, flat], [Packets.CreateService("Notes", note, "Echo")]))
        {
            string path = Path.Combine(Folder, file.Path);
            _ = Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            await File.WriteAllTextAsync(path, file.Content);
        }

        // Stands in for the client: a stream has the packet that `next` holds.
        await File.WriteAllTextAsync(Path.Combine(Folder, "client.c"), """
            #undef NDEBUG
            #include <assert.h>
            #include "packets_client.h"

            static nalix_packet_t next;
            static int held; /* packets that nobody has freed yet */
            static size_t sent; /* bytes of the last request */

            nalix_status_t nalix_session_send(nalix_session_t* s, uint16_t o, const uint8_t* p, size_t n, uint16_t* x)
            { (void)s; (void)o; (void)p; (void)n; (void)x; return NALIX_OK; }
            nalix_status_t nalix_session_request(nalix_session_t* s, uint16_t o, const uint8_t* p, size_t n, uint32_t t, nalix_packet_t* r)
            {
                (void)s; (void)o; (void)p; (void)t;
                sent = n;
                *r = next;
                held += next.payload != NULL;
                return next.payload ? NALIX_OK : NALIX_UNAVAILABLE;
            }
            nalix_status_t nalix_session_stream(nalix_session_t* s, uint16_t o, const uint8_t* p, size_t n, uint32_t t, nalix_stream_t** r)
            { (void)s; (void)o; (void)p; (void)n; (void)t; (void)r; return NALIX_OK; }
            nalix_status_t nalix_stream_next(nalix_stream_t* s, nalix_packet_t* r) { (void)s; *r = next; held++; return NALIX_OK; }
            void nalix_packet_free(nalix_packet_t* p) { held -= p->payload != NULL; memset(p, 0, sizeof(*p)); }

            int main(void)
            {
                uint8_t payload[] = { 2, 0, 0, 0, 'h', 'i', 0 };
                next.payload = payload;

                Note note, none;
                memset(&none, 0, sizeof(none));
                next.opcode = NOTE_OPCODE;
                next.payload_len = 6;
                assert(note_read(&note, &next) == NALIX_OK && note.text.length == 2);
                note_free(&note);
                next.payload_len = 7;
                assert(note_read(&note, &next) == NALIX_DATA_LOSS && memcmp(&note, &none, sizeof(note)) == 0);
                assert(note_next(&note, NULL) == NALIX_DATA_LOSS);

                // A service reads the reply itself, also into the packet it sends.
                next.payload_len = 6;
                note_init(&note);
                note.text.data = payload;
                note.text.length = 1;
                assert(notes_client_echo(NULL, &note, 0, NULL) == NALIX_INVALID_ARGUMENT);
                assert(notes_client_echo(NULL, &note, 0, &note) == NALIX_OK && sent == 5 && note.text.length == 2);
                next.payload_len = 7;
                Note other;
                assert(notes_client_echo(NULL, &note, 0, &other) == NALIX_DATA_LOSS && memcmp(&other, &none, sizeof(other)) == 0);
                note_free(&note);
                next.payload = NULL;
                memset(&other, 1, sizeof(other));
                assert(notes_client_echo(NULL, &none, 0, &other) == NALIX_UNAVAILABLE && memcmp(&other, &none, sizeof(other)) == 0);
                next.payload = payload;
                assert(held == 0);

                Flat flat;
                next.opcode = FLAT_OPCODE;
                next.payload_len = 4;
                assert(flat_read(&flat, &next) == NALIX_OK && flat.id == 2);
                next.payload_len = 5;
                assert(flat_read(&flat, &next) == NALIX_DATA_LOSS && flat.id == 0);
                return 0;
            }
            """);
        _ = await RunAsync("gcc", ["-std=c99", "-g", "-fsanitize=address,undefined", "-Iinclude", "-I" + ClientHeaders,
            "src/packets.c", "src/packets_client.c", "client.c", "-o", "client"]);
        _ = await RunAsync(Path.Combine(Folder, "client"), []);
    }
}
