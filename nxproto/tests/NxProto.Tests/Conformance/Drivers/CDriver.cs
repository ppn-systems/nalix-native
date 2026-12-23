// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Globalization;
using System.Text;
using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;
using NxProto.Infrastructure.Generators.C;

namespace NxProto.Tests.Conformance.Drivers;

/// <summary>
/// Writes the C program that <see cref="WireConformance"/> talks to.
/// </summary>
internal static class CDriver
{
    public static string Create(IReadOnlyList<PacketSchema> packets)
    {
        StringBuilder code = new("""
            #include <inttypes.h>
            #include <stdio.h>
            #include <stdlib.h>
            #include "packets.h"

            static void hex(const void* data, size_t size)
            {
                for (size_t i = 0; i < size; i++) printf("%02X", ((const uint8_t*)data)[i]);
            }


            """);
        foreach (WireType type in PacketSchema.TypesIn(packets).Where(t => t is not WireType.Padding).DistinctBy(t => CTypeMapper.Of(t).Id))
        {
            CTypeMapper c = CTypeMapper.Of(type);
            _ = code.AppendLine(CultureInfo.InvariantCulture, $"static void print_{c.Id}({c.Name} v)\n{{\n    {Print(type)}\n}}\n");
        }

        foreach (PacketSchema packet in packets)
        {
            string function = CNaming.Function(packet.Name);
            bool owns = packet.Fields.Any(f => CTypeMapper.OwnsMemory(f.Type));
            string free = owns ? $"{function}_free(&pkt);" : "";
            _ = code.AppendLine(CultureInfo.InvariantCulture, $$"""
                static void show_{{function}}(const uint8_t* data, size_t size)
                {
                    {{packet.Name}} pkt, copy;
                    if ({{function}}_decode(&pkt, data, size) != size) { printf("refused\n\n"); return; }
                    {{PrintFields(packet.Fields, "pkt")}}
                    printf("\n");
                    if ({{function}}_size(&pkt) != size) abort();
                    uint8_t* out = (uint8_t*)malloc(size);
                    if ({{function}}_encode(&pkt, out, size) != size) abort();
                    hex(out, size);
                    printf("\n");
                    if ({{function}}_encode(&pkt, out, size - 1) != 0) abort();
                    if ({{function}}_decode(&copy, data, size) != size || !{{function}}_equals(&pkt, &copy)) abort();
                    {{free}}
                    {{free.Replace("pkt", "copy", StringComparison.Ordinal)}}
                    free(out);
                    for (size_t i = 0; size < 2000 && i < size; i++) {
                        if ({{function}}_decode(&pkt, data, i) != 0) abort();
                    }
                }

                static void try_{{function}}(const uint8_t* data, size_t size)
                {
                    {{packet.Name}} pkt;
                    bool ok = {{function}}_decode(&pkt, data, size) != 0;
                    printf(ok ? "ok\n" : "bad\n");
                    {{(owns ? $"if (ok) {free}" : "")}}
                }

                """);
        }

        // The data goes to a block of exactly its size, so that the sanitizer notices when more is read.
        return code.AppendLine(CultureInfo.InvariantCulture, $$"""
            int main(void)
            {
                static char line[1 << 22];
                while (fgets(line, sizeof(line), stdin)) {
                    char* name = strchr(line, ' ') + 1;
                    char* digits = strchr(name, ' ') + 1;
                    digits[-1] = 0;
                    size_t size = strcspn(digits, "\r\n") / 2;
                    uint8_t* data = (uint8_t*)malloc(size ? size : 1);
                    for (size_t i = 0; i < size; i++) {
                        char byte[3] = { digits[2 * i], digits[2 * i + 1], 0 };
                        data[i] = (uint8_t)strtoul(byte, NULL, 16);
                    }
                    bool show = line[0] == 's';
                    {{string.Join("\n        ", packets.Select(p => $"if (!strcmp(name, \"{p.Name}\")) (show ? show_{CNaming.Function(p.Name)} : try_{CNaming.Function(p.Name)})(data, size);"))}}
                    free(data);
                }
                return 0;
            }
            """).ToString();
    }

    private static string Print(WireType type) => type switch
    {
        WireType.Header => "printf(\"%u/%u/%u/%u\", v.opcode, v.flags, v.priority, v.sequence_id);",
        WireType.Enumeration enumeration => Print(enumeration.Number),
        WireType.Opaque { Kind: OpaqueKind.DateTime } => Print(new WireType.Scalar(ScalarKind.Int64)),
        WireType.Opaque { Kind: OpaqueKind.Guid } => """
            char text[37];
                Guid again;
                guid_format(v, text);
                if (!guid_parse(text, &again) || memcmp(&v, &again, sizeof(v))) abort();
                printf("%s", text);
            """,
        WireType.Scalar { Kind: ScalarKind.Int128 or ScalarKind.UInt128 } => "hex(&v, 16);",
        WireType.Scalar { Kind: ScalarKind.Single } => "uint32_t bits; memcpy(&bits, &v, 4); printf(\"%\" PRIu32, bits);",
        WireType.Scalar { Kind: ScalarKind.Double } => "uint64_t bits; memcpy(&bits, &v, 8); printf(\"%\" PRIu64, bits);",
        WireType.Scalar { Kind: ScalarKind.UInt64 } => "printf(\"%\" PRIu64, v);",
        WireType.Scalar => "printf(\"%\" PRId64, (int64_t)v);",
        WireType.Opaque { Kind: OpaqueKind.DateTimeOffset } => "printf(\"%\" PRId64 \"@%d\", v.date_time, v.offset_minutes);",
        WireType.Opaque => "hex(v.data, sizeof(v.data));",
        WireType.Text => "if (v.length < 0) { printf(\"null\"); return; }\n    printf(\"x\"); hex(v.data, (size_t)v.length);",
        WireType.Binary => PrintItems("printf(\"%u\", v.data[i]);"),
        WireType.Sequence sequence => PrintItems($"print_{CTypeMapper.Of(sequence.Element).Id}(v.data[i]);"),
        WireType.Map map => PrintItems(
            $"print_{CTypeMapper.Of(map.Key).Id}(v.data[i].key); printf(\":\"); print_{CTypeMapper.Of(map.Value).Id}(v.data[i].value);"),
        WireType.Nullable nullable => $"if (v.has_value) print_{CTypeMapper.Of(nullable.Value).Id}(v.value); else printf(\"none\");",
        WireType.Composite composite => PrintFields(composite.Fields, "v"),
        _ => throw new NotSupportedException(type.ToString())
    };

    private static string PrintItems(string item)
        => $"if (v.count < 0) {{ printf(\"null\"); return; }}\n    printf(\"[\");\n    for (int32_t i = 0; i < v.count; i++) {{ {item} printf(\",\"); }}\n    printf(\"]\");";

    private static string PrintFields(IEnumerable<WireField> fields, string value) => "printf(\"(\");\n    "
        + string.Concat(fields.Where(f => !f.IsPadding).Select(f =>
            $"printf(\"{f.Name}=\"); print_{CTypeMapper.Of(f.Type).Id}({value}.{CNaming.Field(f.Name)}); printf(\";\");\n    "))
        + "printf(\")\");";
}
