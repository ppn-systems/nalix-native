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
        List<WireType> types = PacketSchema.TypesIn(packets);
        CRuntimeTemplate.Write(code, types);
        CValueTemplate.Write(code, types);

        foreach (PacketSchema packet in packets)
        {
            WriteInit(code, packet);
            WriteFree(code, packet);
            WriteEncode(code, packet);
            WriteDecode(code, packet);
            WriteEquals(code, packet);
        }
        WriteAnyPacket(code, PacketSchema.WithOpcode(packets));

        return code.ToString();
    }

    private static void WriteAnyPacket(CodeBuilder code, IReadOnlyList<PacketSchema> packets)
    {
        if (packets.Count == 0)
        {
            return;
        }

        _ = code.AppendLine($$"""
            bool any_packet_decode(AnyPacket* any, const uint8_t* buf, size_t buf_size)
            {
                if (!any) return false;
                memset(any, 0, sizeof(*any));
                PacketHeader header;
                if (packet_header_decode(&header, buf, buf_size) == 0) return false;
                any->opcode = header.opcode;
                size_t size;
                switch (header.opcode) {
            """);
        foreach (PacketSchema packet in packets)
        {
            _ = code.AppendLine($"""
                    case {CNaming.Macro(packet.Name)}_OPCODE:
                        size = {CNaming.Function(packet.Name)}_decode(&any->value.{CNaming.Field(packet.Name)}, buf, buf_size);
                        break;
                """);
        }
        _ = code.AppendLine($$"""
                default:
                    return true;
                }
                if (size == buf_size) return true;
                any_packet_free(any);
                return false;
            }

            void any_packet_free(AnyPacket* any)
            {
                if (!any) return;
                switch (any->opcode) {
            """);
        foreach (PacketSchema packet in packets.Where(CTypeMapper.OwnsMemory))
        {
            _ = code.AppendLine($"""
                    case {CNaming.Macro(packet.Name)}_OPCODE:
                        {CNaming.Function(packet.Name)}_free(&any->value.{CNaming.Field(packet.Name)});
                        break;
                """);
        }
        _ = code.AppendLine("""
                default:
                    break;
                }
                memset(any, 0, sizeof(*any));
            }

            """);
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
        WireField[] owners = [.. packet.Fields.Where(f => CTypeMapper.OwnsMemory(f.Type))];
        if (owners.Length == 0)
        {
            return;
        }

        _ = code.AppendLine($$"""
            void {{CNaming.Function(packet.Name)}}_free({{packet.Name}}* pkt)
            {
                if (!pkt) return;
            """);
        foreach (WireField field in owners)
        {
            _ = code.AppendLine($"    {CTypeMapper.FreeFunction(field.Type)}(&pkt->{CNaming.Field(field.Name)});");
        }
        _ = code.AppendLine("}").AppendLine();
    }

    private static void WriteEncode(CodeBuilder code, PacketSchema packet)
    {
        string function = CNaming.Function(packet.Name);
        _ = code.AppendLine($$"""
            static size_t nx_encode_{{function}}(const {{packet.Name}}* pkt, NxWriter w)
            {
            """);
        foreach (WireField field in packet.Fields)
        {
            _ = code.AppendLine($"    nx_write_{CTypeMapper.Of(field.Type).Id}(&w, pkt->{CNaming.Field(field.Name)});");
        }
        _ = code.AppendLine($$"""
                return w.ok ? w.used : 0;
            }

            size_t {{function}}_size(const {{packet.Name}}* pkt)
            {
                NxWriter w = { NULL, SIZE_MAX, 0, true };
                return pkt ? nx_encode_{{function}}(pkt, w) : 0;
            }

            size_t {{function}}_encode(const {{packet.Name}}* pkt, uint8_t* buf, size_t buf_size)
            {
                NxWriter w = { buf, buf_size, 0, true };
                return pkt && buf ? nx_encode_{{function}}(pkt, w) : 0;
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
        foreach (WireField field in packet.Fields)
        {
            _ = code.AppendLine($"    pkt->{CNaming.Field(field.Name)} = nx_read_{CTypeMapper.Of(field.Type).Id}(&r);");
        }
        _ = code.AppendLine("    if (!r.ok) {");
        if (CTypeMapper.OwnsMemory(packet))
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
        foreach (WireField field in packet.Fields)
        {
            string name = CNaming.Field(field.Name);
            _ = code.AppendLine($"    if (!nx_equal_{CTypeMapper.Of(field.Type).Id}(a->{name}, b->{name})) return false;");
        }
        _ = code.AppendLine("""
                return true;
            }

            """);
    }
}
