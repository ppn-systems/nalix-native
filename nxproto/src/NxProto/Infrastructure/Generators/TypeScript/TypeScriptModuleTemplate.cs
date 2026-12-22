// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;

namespace NxProto.Infrastructure.Generators.TypeScript;

/// <summary>
/// Writes packets.ts: the packets and their codec, on top of <see cref="TypeScriptRuntimeTemplate"/>.
/// </summary>
internal static class TypeScriptModuleTemplate
{
    public static string Render(IReadOnlyList<PacketSchema> packets)
    {
        CodeBuilder code = new();
        _ = code.AppendLine(TypeScriptRuntimeTemplate.Code);
        foreach (PacketSchema packet in packets)
        {
            WritePacket(code, packet);
        }
        return code.ToString();
    }

    private static void WritePacket(CodeBuilder code, PacketSchema packet)
    {
        string name = packet.Name;
        _ = code.AppendLine($$"""
            /**
             * {{name}}: {{(packet.IsVariable ? "at least " : "")}}{{packet.MinimumSize}} bytes, opcode 0x{{packet.Opcode:X4}}.
             */
            export class {{name}} {
              public static readonly OPCODE: number = 0x{{packet.Opcode:X4}};
              /** Size in bytes{{(packet.IsVariable ? " when every variable field is empty" : "")}}. */
              public static readonly MIN_SIZE: number = {{packet.MinimumSize}};

            """);
        foreach (PacketField field in packet.Fields)
        {
            string type = TypeScriptTypeMapper.Name(field.Type);
            _ = code.AppendLine(field.IsNullable
                ? $"  public {TypeScriptTypeMapper.Property(field.Name)}: {type} | null = null;"
                : $"  public {TypeScriptTypeMapper.Property(field.Name)}: {type} = {TypeScriptTypeMapper.Default(field.Type)};");
        }

        _ = code.AppendLine($$"""

              public encode(): Uint8Array {
                const w = new WireWriter({{name}}.MIN_SIZE);
            """);
        foreach (PacketField field in packet.Fields)
        {
            string property = $"this.{TypeScriptTypeMapper.Property(field.Name)}";
            _ = code.AppendLine(field.IsNullable
                ? $"    w.optional({property}, (value) => {TypeScriptTypeMapper.Write(field.Type, "value")});"
                : $"    {TypeScriptTypeMapper.Write(field.Type, property)};");
        }

        _ = code.AppendLine($$"""
                return w.finish();
              }

              public static decode(raw: Uint8Array | ArrayBuffer): {{name}} {
                const r = new WireReader(raw instanceof Uint8Array ? raw : new Uint8Array(raw));
                const pkt = new {{name}}();
            """);
        foreach (PacketField field in packet.Fields)
        {
            string read = TypeScriptTypeMapper.Read(field.Type);
            _ = code.AppendLine($"    pkt.{TypeScriptTypeMapper.Property(field.Name)} = {(field.IsNullable ? $"r.optional(() => {read})" : read)};");
        }
        _ = code.AppendLine("""
                return pkt;
              }
            }

            """);
    }
}
