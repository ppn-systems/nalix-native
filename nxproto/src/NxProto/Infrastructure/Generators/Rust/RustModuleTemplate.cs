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

        foreach (PacketSchema packet in packets)
        {
            WriteStruct(code, packet);
            WriteDefault(code, packet);
            WriteCodec(code, packet);
        }

        return code.AppendLine("""
            #[cfg(test)]
            #[path = "packets_tests.rs"]
            mod tests;
            """).ToString();
    }

    private static void WriteStruct(CodeBuilder code, PacketSchema packet)
    {
        string size = (packet.IsVariable ? "at least " : "") + packet.MinimumSize;
        string copy = packet.Fields.Any(f => f.Type is WireType.Prefixed) ? "" : ", Copy";
        string @default = DerivesDefault(packet) ? ", Default" : "";
        _ = code.AppendLine($$"""
            /// {{packet.Name}}: {{size}} bytes, opcode 0x{{packet.Opcode:X4}}.
            #[repr(C)]
            #[derive(Debug, Clone{{copy}}{{@default}}, PartialEq)]
            pub struct {{packet.Name}} {
            """);
        foreach (PacketField field in packet.Fields)
        {
            string type = RustTypeMapper.Name(field.Type);
            _ = code.AppendLine($"    pub {RustNaming.Field(field.Name)}: {(field.IsNullable ? $"Option<{type}>" : type)},");
        }
        _ = code.AppendLine("}").AppendLine();
    }

    // Rust derives Default only for arrays of up to 32 elements.
    private static bool DerivesDefault(PacketSchema packet) => !packet.Fields.Any(IsLongArray);

    private static bool IsLongArray(PacketField field) => field is { IsNullable: false, Type: WireType.Opaque { MinimumSize: > 32 } };

    private static void WriteDefault(CodeBuilder code, PacketSchema packet)
    {
        if (DerivesDefault(packet))
        {
            return;
        }

        _ = code.AppendLine($$"""
            impl Default for {{packet.Name}} {
                fn default() -> Self {
                    Self {
            """);
        foreach (PacketField field in packet.Fields)
        {
            string value = IsLongArray(field) ? $"[0; {field.Type.MinimumSize}]" : "Default::default()";
            _ = code.AppendLine($"            {RustNaming.Field(field.Name)}: {value},");
        }
        _ = code.AppendLine("""
                    }
                }
            }

            """);
    }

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
            """);
        foreach (PacketField field in packet.Fields)
        {
            string name = $"self.{RustNaming.Field(field.Name)}";
            _ = code.AppendLine(field.IsNullable
                ? $$"""
                            w.put(&[{{name}}.is_some() as u8])?;
                            if let Some(value) = &{{name}} {
                                {{RustTypeMapper.WriteReferenced(field.Type, "value")}}?;
                            }
                    """
                : $"        {RustTypeMapper.Write(field.Type, name)}?;");
        }

        _ = code.AppendLine("""
                    Ok(w.offset)
                }

                /// Reads a packet from the start of `buf`.
                pub fn decode(buf: &[u8]) -> Result<Self, PacketError> {
                    let mut r = Reader { buf };
                    Ok(Self {
            """);
        foreach (PacketField field in packet.Fields)
        {
            string read = RustTypeMapper.Read(field.Type);
            string value = field.IsNullable ? $"if r.flag()? {{ Some({read}) }} else {{ None }}" : read;
            _ = code.AppendLine($"            {RustNaming.Field(field.Name)}: {value},");
        }
        _ = code.AppendLine("""
                    })
                }
            }

            """);
    }
}
