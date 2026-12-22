// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NXProto.Core.Models;

namespace NXProto.Engine.Generators.C;

/// <summary>
/// Writes packets.c: the codec of every packet, on top of <see cref="CRuntime"/>.
/// </summary>
internal static class CSourceFile
{
    public static string Write(IReadOnlyList<PacketSchema> packets)
    {
        SourceWriter code = new();
        CRuntime.Write(code, packets.SelectMany(p => p.Fields));

        foreach (PacketSchema packet in packets)
        {
            WriteInit(code, packet);
            WriteFree(code, packet);
            WriteSerialize(code, packet);
            WriteDeserialize(code, packet);
            WriteEquals(code, packet);
        }

        return code.ToString();
    }

    private static void WriteInit(SourceWriter code, PacketSchema packet)
    {
        string header = packet.Fields.First(f => f.IsHeader).Name;
        _ = code.Line($$"""
            void {{CType.Lower(packet.Name)}}_init({{packet.Name}}* pkt)
            {
                if (!pkt) return;
                memset(pkt, 0, sizeof(*pkt));
                pkt->{{header}}.OpCode = PACKET_{{packet.Name.ToUpperInvariant()}}_OPCODE;
            }

            """);
    }

    private static void WriteFree(SourceWriter code, PacketSchema packet)
    {
        FieldSchema[] owners = [.. packet.Fields.Where(f => CType.OwnsMemory(f.Type))];
        if (owners.Length == 0)
        {
            return;
        }

        _ = code.Line($$"""
            void {{CType.Lower(packet.Name)}}_free({{packet.Name}}* pkt)
            {
                if (!pkt) return;
            """);
        foreach (FieldSchema field in owners)
        {
            _ = code.Line($"    {CType.FreeFunction(field.Type)}(&pkt->{field.Name});");
        }
        _ = code.Line("}").Line();
    }

    private static void WriteSerialize(SourceWriter code, PacketSchema packet)
    {
        _ = code.Line($$"""
            size_t {{CType.Lower(packet.Name)}}_serialize(const {{packet.Name}}* pkt, uint8_t* buf, size_t buf_size)
            {
                if (!pkt || !buf) return 0;
                NxWriter w = { buf, buf_size, 0, true };
            """);
        foreach (FieldSchema field in packet.Fields)
        {
            string write = $"nx_write_{CType.Of(field.Type).Id}(&w, pkt->{field.Name});";
            _ = code.Line(field.IsNullable
                ? $"    nx_put_le(&w, pkt->has_{field.Name} ? 1 : 0, 1);\n    if (pkt->has_{field.Name}) {write}"
                : $"    {write}");
        }
        _ = code.Line("""
                return w.ok ? w.used : 0;
            }

            """);
    }

    private static void WriteDeserialize(SourceWriter code, PacketSchema packet)
    {
        string lower = CType.Lower(packet.Name);
        _ = code.Line($$"""
            size_t {{lower}}_deserialize({{packet.Name}}* pkt, const uint8_t* buf, size_t buf_size)
            {
                if (!pkt || !buf) return 0;
                memset(pkt, 0, sizeof(*pkt));
                NxReader r = { buf, buf_size, 0, true };
            """);
        foreach (FieldSchema field in packet.Fields)
        {
            string read = $"pkt->{field.Name} = nx_read_{CType.Of(field.Type).Id}(&r);";
            _ = code.Line(field.IsNullable
                ? $"    pkt->has_{field.Name} = nx_get_flag(&r);\n    if (pkt->has_{field.Name}) {read}"
                : $"    {read}");
        }
        _ = code.Line("    if (!r.ok) {");
        if (packet.Fields.Any(f => CType.OwnsMemory(f.Type)))
        {
            _ = code.Line($"        {lower}_free(pkt);");
        }
        _ = code.Line("""
                    memset(pkt, 0, sizeof(*pkt));
                    return 0;
                }
                return r.used;
            }

            """);
    }

    private static void WriteEquals(SourceWriter code, PacketSchema packet)
    {
        _ = code.Line($$"""
            bool {{CType.Lower(packet.Name)}}_equals(const {{packet.Name}}* a, const {{packet.Name}}* b)
            {
                if (!a || !b) return false;
            """);
        foreach (FieldSchema field in packet.Fields)
        {
            string differ = $"!nx_equal_{CType.Of(field.Type).Id}(a->{field.Name}, b->{field.Name})";
            _ = code.Line(field.IsNullable
                ? $"    if (a->has_{field.Name} != b->has_{field.Name}) return false;\n    if (a->has_{field.Name} && {differ}) return false;"
                : $"    if ({differ}) return false;");
        }
        _ = code.Line("""
                return true;
            }

            """);
    }
}
