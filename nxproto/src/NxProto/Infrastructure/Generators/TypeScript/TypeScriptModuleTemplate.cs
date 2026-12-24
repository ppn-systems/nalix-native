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
        List<WireType> types = PacketSchema.TypesIn(packets);
        TypeScriptRuntimeTemplate.Write(code, types);
        foreach (WireType.Enumeration enumeration in types.OfType<WireType.Enumeration>())
        {
            WriteEnumeration(code, enumeration);
        }
        foreach (WireType.Composite composite in types.OfType<WireType.Composite>())
        {
            WriteStructure(code, composite);
        }
        foreach (PacketSchema packet in packets)
        {
            WritePacket(code, packet);
        }
        WriteAnyPacket(code, PacketSchema.WithOpcode(packets));
        return code.ToString();
    }

    // An object and a type of the same name work like an enum, also where types are only stripped.
    private static void WriteEnumeration(CodeBuilder code, WireType.Enumeration enumeration)
    {
        string name = enumeration.Name;
        WriteSummary(code, enumeration.Summary, "");
        _ = code.AppendLine($"export const {name} = {{");
        foreach (WireEnumValue value in enumeration.Values)
        {
            WriteSummary(code, value.Summary, "  ");
            _ = code.AppendLine($"  {value.Name}: {TypeScriptTypeMapper.Number(enumeration, value.Value)},");
        }
        _ = code.AppendLine("} as const;");
        WriteSummary(code, enumeration.Summary, "");
        _ = code.AppendLine(enumeration.IsFlags
            ? $"export type {name} = {TypeScriptTypeMapper.Name(enumeration.Number)};"
            : $"export type {name} = (typeof {name})[keyof typeof {name}];").AppendLine();
    }

    private static void WriteSummary(CodeBuilder code, string summary, string indent)
    {
        if (summary.Length > 0)
        {
            _ = code.AppendLine($"{indent}/** {Escape(summary)} */");
        }
    }

    private static string Escape(string summary) => summary.Replace("*/", "*\\/", StringComparison.Ordinal);

    private static void WriteStructure(CodeBuilder code, WireType.Composite composite)
    {
        WireField[] named = [.. composite.Fields.Where(f => !f.IsPadding)];
        WriteSummary(code, composite.Summary, "");
        _ = code.AppendLine($"export interface {composite.Name} {{");
        foreach (WireField field in named)
        {
            WriteSummary(code, field.Summary, "  ");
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
        _ = code.AppendLine("/**");
        if (packet.Summary.Length > 0)
        {
            _ = code.AppendLine($" * {Escape(packet.Summary)}\n *");
        }
        _ = code.AppendLine($$"""
             * {{name}}: {{(packet.IsVariable ? "at least " : "")}}{{packet.MinimumSize}} bytes, opcode 0x{{packet.Opcode:X4}}.
             */
            export class {{name}} {
              public static readonly OPCODE: number = 0x{{packet.Opcode:X4}};
              /** Size in bytes{{(packet.IsVariable ? " when every variable field is empty" : "")}}. */
              public static readonly MIN_SIZE: number = {{packet.MinimumSize}};

            """);
        foreach (WireField field in packet.Fields)
        {
            WriteSummary(code, field.Summary, "  ");
            _ = code.AppendLine($"  public {TypeScriptTypeMapper.Property(field.Name)}: {TypeScriptTypeMapper.Name(field.Type)};");
        }

        _ = code.AppendLine($$"""

              /** Starts with the given properties; all others are zero, empty or null. */
              constructor(init: PacketInit<{{name}}> = {}) {
            """);
        foreach (WireField field in packet.Fields)
        {
            string property = TypeScriptTypeMapper.Property(field.Name);
            string value = field.IsHeader ? $"new PacketHeader({name}.OPCODE)" : TypeScriptTypeMapper.Default(field.Type);
            _ = code.AppendLine($"    this.{property} = init.{property} ?? {value};");
        }

        _ = code.AppendLine($$"""
              }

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

              /** Reads the packet in `raw`. Nothing may follow it there. */
              public static decode(raw: Uint8Array | ArrayBuffer): {{name}} {
                const r = new WireReader(raw instanceof Uint8Array ? raw : new Uint8Array(raw));
                return r.end(new {{name}}({
            """);
        foreach (WireField field in packet.Fields)
        {
            _ = code.AppendLine($"      {TypeScriptTypeMapper.Property(field.Name)}: {TypeScriptTypeMapper.Read(field.Type)},");
        }
        _ = code.AppendLine("""
                }));
              }
            }

            """);
    }

    private static void WriteAnyPacket(CodeBuilder code, IReadOnlyList<PacketSchema> packets)
    {
        if (packets.Count == 0)
        {
            return;
        }

        _ = code.AppendLine($$"""
            /** Any of the packets that have an opcode. */
            export type AnyPacket =
              | {{string.Join("\n  | ", packets.Select(p => p.Name))}};

            /** Reads the packet in `raw`, whichever it is. Returns undefined when the opcode is that of no packet here. */
            export function decodePacket(raw: Uint8Array | ArrayBuffer): AnyPacket | undefined {
              const data = raw instanceof Uint8Array ? raw : new Uint8Array(raw);
              switch (new WireReader(data).header().opcode) {
            """);
        foreach (PacketSchema packet in packets)
        {
            _ = code.AppendLine($"    case {packet.Name}.OPCODE: return {packet.Name}.decode(data);");
        }
        _ = code.AppendLine("""
                default: return undefined;
              }
            }

            """);
    }
}
