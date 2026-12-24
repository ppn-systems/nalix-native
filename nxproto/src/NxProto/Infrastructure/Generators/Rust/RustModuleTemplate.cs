// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Globalization;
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

        List<WireType> types = PacketSchema.TypesIn(packets);
        foreach (WireType.Enumeration enumeration in types.OfType<WireType.Enumeration>())
        {
            WriteEnumeration(code, enumeration);
        }
        foreach (WireType.Composite composite in types.OfType<WireType.Composite>())
        {
            WriteSummary(code, composite.Summary, "");
            WriteStruct(code, composite.Name, composite.Fields, "Default, ");
            _ = code.AppendLine($"impl {composite.Name} {{");
            WriteFunctions(code, composite.Fields);
        }
        foreach (PacketSchema packet in packets)
        {
            if (packet.Summary.Length > 0)
            {
                _ = code.AppendLine($"/// {packet.Summary}\n///");
            }
            string size = (packet.IsVariable ? "at least " : "") + packet.MinimumSize;
            _ = code.AppendLine($"/// {packet.Name}: {size} bytes, opcode 0x{packet.Opcode:X4}.");
            WriteStruct(code, packet.Name, packet.Fields, "");
            WriteDefault(code, packet);
            WriteCodec(code, packet);
        }
        WriteAnyPacket(code, PacketSchema.WithOpcode(packets));

        return code.AppendLine("""
            #[cfg(test)]
            #[path = "packets_tests.rs"]
            mod tests;
            """).ToString();
    }

    // A struct around the number, because any number can arrive and values can be combined.
    private static void WriteEnumeration(CodeBuilder code, WireType.Enumeration enumeration)
    {
        string name = enumeration.Name;
        WriteSummary(code, enumeration.Summary, "");
        _ = code.AppendLine($$"""
            #[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
            pub struct {{name}}(pub {{RustTypeMapper.Name(enumeration.Number)}});

            impl {{name}} {
            """);
        foreach (WireEnumValue value in enumeration.Values)
        {
            WriteSummary(code, value.Summary, "    ");
            _ = code.AppendLine(CultureInfo.InvariantCulture, $"    pub const {RustNaming.Constant(value.Name)}: Self = Self({value.Value});");
        }
        if (enumeration.IsFlags)
        {
            _ = code.AppendLine("""

                    /// Whether all bits of `other` are set.
                    pub const fn contains(self, other: Self) -> bool {
                        self.0 & other.0 == other.0
                    }
                """);
        }
        _ = code.AppendLine("}").AppendLine();
        if (enumeration.IsFlags)
        {
            _ = code.AppendLine($$"""
                impl core::ops::BitOr for {{name}} {
                    type Output = Self;

                    fn bitor(self, other: Self) -> Self {
                        Self(self.0 | other.0)
                    }
                }

                """);
        }

        _ = code.AppendLine($$"""
            impl core::fmt::Debug for {{name}} {
                fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                    match *self {
            """);
        foreach (WireEnumValue value in enumeration.Values.DistinctBy(v => v.Value))
        {
            _ = code.AppendLine($"            Self::{RustNaming.Constant(value.Name)} => f.write_str(\"{value.Name}\"),");
        }
        _ = code.AppendLine($$"""
                        #[allow(unreachable_patterns)]
                        Self(other) => write!(f, "{{name}}({other})"),
                    }
                }
            }

            """);
    }

    private static void WriteSummary(CodeBuilder code, string summary, string indent)
    {
        if (summary.Length > 0)
        {
            _ = code.AppendLine($"{indent}/// {summary}");
        }
    }

    private static void WriteDefault(CodeBuilder code, PacketSchema packet)
    {
        _ = code.AppendLine($$"""
            impl Default for {{packet.Name}} {
                fn default() -> Self {
                    Self {
            """);
        foreach (WireField field in packet.Fields)
        {
            string value = field.IsHeader ? "PacketHeader { opcode: Self::OPCODE, ..Default::default() }" : "Default::default()";
            _ = code.AppendLine($"            {RustNaming.Field(field.Name)}: {value},");
        }
        _ = code.AppendLine("""
                    }
                }
            }

            """);
    }

    private static void WriteStruct(CodeBuilder code, string name, IReadOnlyList<WireField> fields, string derived)
    {
        string copy = fields.Any(f => OwnsMemory(f.Type)) ? "" : ", Copy";
        _ = code.AppendLine($$"""
            #[derive(Debug, Clone{{copy}}, {{derived}}PartialEq)]
            pub struct {{name}} {
            """);
        foreach (WireField field in fields.Where(f => !f.IsPadding))
        {
            WriteSummary(code, field.Summary, "    ");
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

                /// Reads the packet in `buf`. Nothing may follow it there.
                pub fn decode(buf: &[u8]) -> Result<Self, PacketError> {
                    let mut r = Reader { buf };
                    let packet = Self::read(&mut r)?;
                    r.end(packet)
                }

            """);
        WriteFunctions(code, packet.Fields);
    }

    private static void WriteAnyPacket(CodeBuilder code, IReadOnlyList<PacketSchema> packets)
    {
        if (packets.Count == 0)
        {
            return;
        }

        string copy = packets.Any(p => p.Fields.Any(f => OwnsMemory(f.Type))) ? "" : ", Copy";
        _ = code.AppendLine($$"""
            /// Any of the packets that have an opcode.
            #[derive(Debug, Clone{{copy}}, PartialEq)]
            #[allow(clippy::large_enum_variant)]
            pub enum AnyPacket {
            """);
        foreach (PacketSchema packet in packets)
        {
            _ = code.AppendLine($"    {packet.Name}({packet.Name}),");
        }
        _ = code.AppendLine("""
            }

            impl AnyPacket {
                /// Reads the packet in `buf`, whichever it is. None when the opcode is that of no packet here.
                pub fn decode(buf: &[u8]) -> Result<Option<Self>, PacketError> {
                    Ok(Some(match PacketHeader::decode(buf)?.opcode {
            """);
        foreach (PacketSchema packet in packets)
        {
            _ = code.AppendLine($"            {packet.Name}::OPCODE => Self::{packet.Name}({packet.Name}::decode(buf)?),");
        }
        _ = code.AppendLine("""
                        _ => return Ok(None),
                    }))
                }

                pub fn opcode(&self) -> u16 {
                    match self {
            """);
        foreach (PacketSchema packet in packets)
        {
            _ = code.AppendLine($"            Self::{packet.Name}(_) => {packet.Name}::OPCODE,");
        }
        _ = code.AppendLine("""
                    }
                }
            }

            """);
        foreach (PacketSchema packet in packets)
        {
            _ = code.AppendLine($$"""
                impl From<{{packet.Name}}> for AnyPacket {
                    fn from(packet: {{packet.Name}}) -> Self {
                        Self::{{packet.Name}}(packet)
                    }
                }

                """);
        }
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
