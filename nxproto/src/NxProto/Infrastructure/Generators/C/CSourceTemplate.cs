// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;

namespace NxProto.Infrastructure.Generators.C;

/// <summary>
/// Writes packets.c: the codec of every packet, on top of <see cref="CRuntimeTemplate"/>.
/// </summary>
internal static class CSourceTemplate
{
    public static string Render(IReadOnlyList<PacketSchema> packets)
    {
        CodeBuilder code = new();
        CRuntimeTemplate.Write(code, packets.SelectMany(p => p.Fields));

        foreach (PacketSchema packet in packets)
        {
            WriteInit(code, packet);
            WriteFree(code, packet);
            WriteEncode(code, packet);
            WriteDecode(code, packet);
            WriteEquals(code, packet);
        }

        return code.ToString();
    }

    private static void WriteInit(CodeBuilder code, PacketSchema packet)
    {
        string header = CNaming.Field(packet.Fields.First(f => f.IsHeader).Name);
        _ = code.AppendLine($$"""
            void {{CNaming.Function(packet.Name)}}_init({{packet.Name}}* pkt)
            {
                if (!pkt) return;
                memset(pkt, 0, sizeof(*pkt));
                pkt->{{header}}.opcode = {{CNaming.Macro(packet.Name)}}_OPCODE;
            }

            """);
    }

    private static void WriteFree(CodeBuilder code, PacketSchema packet)
    {
        PacketField[] owners = [.. packet.Fields.Where(f => CTypeMapper.OwnsMemory(f.Type))];
        if (owners.Length == 0)
        {
            return;
        }

        _ = code.AppendLine($$"""
            void {{CNaming.Function(packet.Name)}}_free({{packet.Name}}* pkt)
            {
                if (!pkt) return;
            """);
        foreach (PacketField field in owners)
        {
            _ = code.AppendLine($"    {CTypeMapper.FreeFunction(field.Type)}(&pkt->{CNaming.Field(field.Name)});");
        }
        _ = code.AppendLine("}").AppendLine();
    }

    private static void WriteEncode(CodeBuilder code, PacketSchema packet)
    {
        _ = code.AppendLine($$"""
            size_t {{CNaming.Function(packet.Name)}}_encode(const {{packet.Name}}* pkt, uint8_t* buf, size_t buf_size)
            {
                if (!pkt || !buf) return 0;
                NxWriter w = { buf, buf_size, 0, true };
            """);
        foreach (PacketField field in packet.Fields)
        {
            string write = $"nx_write_{CTypeMapper.Of(field.Type).Id}(&w, pkt->{CNaming.Field(field.Name)});";
            _ = code.AppendLine(field.IsNullable
                ? $"    nx_put_le(&w, pkt->{CNaming.Presence(field.Name)} ? 1 : 0, 1);\n    if (pkt->{CNaming.Presence(field.Name)}) {write}"
                : $"    {write}");
        }
        _ = code.AppendLine("""
                return w.ok ? w.used : 0;
            }

            """);
    }

    private static void WriteDecode(CodeBuilder code, PacketSchema packet)
    {
        string function = CNaming.Function(packet.Name);
        _ = code.AppendLine($$"""
            size_t {{function}}_decode({{packet.Name}}* pkt, const uint8_t* buf, size_t buf_size)
            {
                if (!pkt || !buf) return 0;
                memset(pkt, 0, sizeof(*pkt));
                NxReader r = { buf, buf_size, 0, true };
            """);
        foreach (PacketField field in packet.Fields)
        {
            string read = $"pkt->{CNaming.Field(field.Name)} = nx_read_{CTypeMapper.Of(field.Type).Id}(&r);";
            _ = code.AppendLine(field.IsNullable
                ? $"    pkt->{CNaming.Presence(field.Name)} = nx_get_flag(&r);\n    if (pkt->{CNaming.Presence(field.Name)}) {read}"
                : $"    {read}");
        }
        _ = code.AppendLine("    if (!r.ok) {");
        if (packet.Fields.Any(f => CTypeMapper.OwnsMemory(f.Type)))
        {
            _ = code.AppendLine($"        {function}_free(pkt);");
        }
        _ = code.AppendLine("""
                    memset(pkt, 0, sizeof(*pkt));
                    return 0;
                }
                return r.used;
            }

            """);
    }

    private static void WriteEquals(CodeBuilder code, PacketSchema packet)
    {
        _ = code.AppendLine($$"""
            bool {{CNaming.Function(packet.Name)}}_equals(const {{packet.Name}}* a, const {{packet.Name}}* b)
            {
                if (!a || !b) return false;
            """);
        foreach (PacketField field in packet.Fields)
        {
            string differ = $"!nx_equal_{CTypeMapper.Of(field.Type).Id}(a->{CNaming.Field(field.Name)}, b->{CNaming.Field(field.Name)})";
            _ = code.AppendLine(field.IsNullable
                ? $"    if (a->{CNaming.Presence(field.Name)} != b->{CNaming.Presence(field.Name)}) return false;\n    if (a->{CNaming.Presence(field.Name)} && {differ}) return false;"
                : $"    if ({differ}) return false;");
        }
        _ = code.AppendLine("""
                return true;
            }

            """);
    }
}
