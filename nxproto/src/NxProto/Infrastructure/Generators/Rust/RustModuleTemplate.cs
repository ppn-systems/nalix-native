// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;

namespace NxProto.Infrastructure.Generators.Rust;

/// <summary>
/// Writes packets.rs: the packets and their codec, on top of <see cref="RustRuntimeTemplate"/>.
/// </summary>
internal static class RustModuleTemplate
{
    public static string Render(IReadOnlyList<PacketSchema> packets)
    {
        CodeBuilder code = new();
        RustRuntimeTemplate.Write(code, packets);

        foreach (WireType.Composite composite in PacketSchema.TypesIn(packets).OfType<WireType.Composite>())
        {
            WriteStruct(code, composite.Name, composite.Fields);
            _ = code.AppendLine($"impl {composite.Name} {{");
            WriteFunctions(code, composite.Fields);
        }
        foreach (PacketSchema packet in packets)
        {
            string size = (packet.IsVariable ? "at least " : "") + packet.MinimumSize;
            _ = code.AppendLine($"/// {packet.Name}: {size} bytes, opcode 0x{packet.Opcode:X4}.");
            WriteStruct(code, packet.Name, packet.Fields);
            WriteCodec(code, packet);
        }

        return code.AppendLine("""
            #[cfg(test)]
            #[path = "packets_tests.rs"]
            mod tests;
            """).ToString();
    }

    private static void WriteStruct(CodeBuilder code, string name, IReadOnlyList<WireField> fields)
    {
        string copy = fields.Any(f => OwnsMemory(f.Type)) ? "" : ", Copy";
        _ = code.AppendLine($$"""
            #[derive(Debug, Clone{{copy}}, Default, PartialEq)]
            pub struct {{name}} {
            """);
        foreach (WireField field in fields.Where(f => !f.IsPadding))
        {
            _ = code.AppendLine($"    pub {RustNaming.Field(field.Name)}: {RustTypeMapper.Name(field.Type)},");
        }
        _ = code.AppendLine("}").AppendLine();
    }

    private static bool OwnsMemory(WireType type) => type is WireType.Prefixed || type.Parts.Any(OwnsMemory);

    private static void WriteCodec(CodeBuilder code, PacketSchema packet)
    {
        _ = code.AppendLine($$"""
            impl {{packet.Name}} {
                /// Size in bytes{{(packet.IsVariable ? " when every variable field is empty" : "")}}.
                pub const MIN_SIZE: usize = {{packet.MinimumSize}};
                pub const OPCODE: u16 = 0x{{packet.Opcode:X4}};

                /// Writes the packet to the start of `buf` and returns its size.
                pub fn encode(&self, buf: &mut [u8]) -> Result<usize, PacketError> {
                    let mut w = Writer { buf, offset: 0 };
                    self.write(&mut w)?;
                    Ok(w.offset)
                }

                /// Reads a packet from the start of `buf`.
                pub fn decode(buf: &[u8]) -> Result<Self, PacketError> {
                    Self::read(&mut Reader { buf })
                }

            """);
        WriteFunctions(code, packet.Fields);
    }

    /// <summary>Writes the functions <c>write</c> and <c>read</c>, and the end of the impl block.</summary>
    private static void WriteFunctions(CodeBuilder code, IReadOnlyList<WireField> fields)
    {
        _ = code.AppendLine("    fn write(&self, w: &mut Writer<'_>) -> Result<(), PacketError> {");
        foreach (WireField field in fields)
        {
            _ = code.AppendLine(field.Type is WireType.Padding padding
                ? $"        w.put(&[0; {padding.Size}])?;"
                : $"        {RustTypeMapper.Write(field.Type, $"self.{RustNaming.Field(field.Name)}")}?;");
        }
        _ = code.AppendLine("""
                    Ok(())
                }

                fn read(r: &mut Reader<'_>) -> Result<Self, PacketError> {
                    Ok(Self {
            """);

        // The values of a struct expression are evaluated in the order they are written.
        for (int i = 0; i < fields.Count; i++)
        {
            if (fields[i].IsPadding)
            {
                continue;
            }
            string read = RustTypeMapper.Read(fields[i].Type);
            string value = fields.ElementAtOrDefault(i + 1)?.Type is WireType.Padding padding
                ? $"{{ let value = {read}; r.slice({padding.Size})?; value }}"
                : read;
            _ = code.AppendLine($"            {RustNaming.Field(fields[i].Name)}: {value},");
        }
        _ = code.AppendLine("""
                    })
                }
            }

            """);
    }
}
