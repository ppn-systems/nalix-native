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
        foreach (WireType.Composite composite in PacketSchema.TypesIn(packets).OfType<WireType.Composite>())
        {
            WriteStructure(code, composite);
        }
        foreach (PacketSchema packet in packets)
        {
            WritePacket(code, packet);
        }
        return code.ToString();
    }

    private static void WriteStructure(CodeBuilder code, WireType.Composite composite)
    {
        WireField[] named = [.. composite.Fields.Where(f => !f.IsPadding)];
        _ = code.AppendLine($"export interface {composite.Name} {{");
        foreach (WireField field in named)
        {
            _ = code.AppendLine($"  {TypeScriptTypeMapper.Property(field.Name)}: {TypeScriptTypeMapper.Name(field.Type)};");
        }
        _ = code.AppendLine($$"""
            }

            function write{{composite.Name}}(w: WireWriter, value: {{composite.Name}}): void {
            """);
        foreach (WireField field in composite.Fields)
        {
            _ = code.AppendLine(field.Type is WireType.Padding padding
                ? $"  w.skip({padding.Size});"
                : $"  {TypeScriptTypeMapper.Write(field.Type, $"value.{TypeScriptTypeMapper.Property(field.Name)}")};");
        }

        // The values of an object literal are evaluated in the order they are written.
        _ = code.AppendLine($$"""
            }

            function read{{composite.Name}}(r: WireReader): {{composite.Name}} {
              return {
            """);
        for (int i = 0; i < composite.Fields.Count; i++)
        {
            WireField field = composite.Fields[i];
            if (!field.IsPadding)
            {
                string read = TypeScriptTypeMapper.Read(field.Type);
                string value = composite.Fields.ElementAtOrDefault(i + 1)?.Type is WireType.Padding padding
                    ? $"r.skipAfter({read}, {padding.Size})"
                    : read;
                _ = code.AppendLine($"    {TypeScriptTypeMapper.Property(field.Name)}: {value},");
            }
        }
        _ = code.AppendLine("""
              };
            }

            """);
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
        foreach (WireField field in packet.Fields)
        {
            string value = TypeScriptTypeMapper.Default(field.Type);
            _ = code.AppendLine($"  public {TypeScriptTypeMapper.Property(field.Name)}: {TypeScriptTypeMapper.Name(field.Type)} = {value};");
        }

        _ = code.AppendLine($$"""

              public encode(): Uint8Array {
                const w = new WireWriter({{name}}.MIN_SIZE);
            """);
        foreach (WireField field in packet.Fields)
        {
            _ = code.AppendLine($"    {TypeScriptTypeMapper.Write(field.Type, $"this.{TypeScriptTypeMapper.Property(field.Name)}")};");
        }

        _ = code.AppendLine($$"""
                return w.finish();
              }

              public static decode(raw: Uint8Array | ArrayBuffer): {{name}} {
                const r = new WireReader(raw instanceof Uint8Array ? raw : new Uint8Array(raw));
                const pkt = new {{name}}();
            """);
        foreach (WireField field in packet.Fields)
        {
            _ = code.AppendLine($"    pkt.{TypeScriptTypeMapper.Property(field.Name)} = {TypeScriptTypeMapper.Read(field.Type)};");
        }
        _ = code.AppendLine("""
                return pkt;
              }
            }

            """);
    }
}
