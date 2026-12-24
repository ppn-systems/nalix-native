// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Globalization;
using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;

namespace NxProto.Infrastructure.Generators.Python;

/// <summary>
/// Writes packets.py: the packets and their codec, on top of <see cref="PythonRuntimeTemplate"/>.
/// </summary>
internal static class PythonModuleTemplate
{
    public static string Render(IReadOnlyList<PacketSchema> packets)
    {
        CodeBuilder code = new();
        List<WireType> types = PacketSchema.TypesIn(packets);
        IReadOnlyList<PacketSchema> known = PacketSchema.WithOpcode(packets);
        PythonRuntimeTemplate.Write(code, types, hasAnyPacket: known.Count > 0);
        foreach (WireType.Enumeration enumeration in types.OfType<WireType.Enumeration>())
        {
            WriteEnumeration(code, enumeration);
        }
        HashSet<WireType> keys = [.. types.OfType<WireType.Map>().Where(m => PythonTypeMapper.IsHashable(m.Key)).SelectMany(m => WithParts(m.Key))];
        foreach (WireType.Composite composite in types.OfType<WireType.Composite>())
        {
            WriteStructure(code, composite, isFrozen: keys.Contains(composite));
        }
        foreach (PacketSchema packet in packets)
        {
            WritePacket(code, packet);
        }
        WriteAnyPacket(code, known);
        return code.ToString();
    }

    private static IEnumerable<WireType> WithParts(WireType type) => type.Parts.SelectMany(WithParts).Prepend(type);

    private static void WriteEnumeration(CodeBuilder code, WireType.Enumeration enumeration)
    {
        _ = code.AppendLine($"class {enumeration.Name}({(enumeration.IsFlags ? "IntFlag" : "_OpenEnum")}):");
        if (enumeration.Summary.Length > 0)
        {
            WriteSummary(code, enumeration.Summary);
            _ = code.AppendLine();
        }
        foreach (WireEnumValue value in enumeration.Values)
        {
            string number = PythonTypeMapper.Number(enumeration, value.Value).ToString(CultureInfo.InvariantCulture);
            _ = code.AppendLine($"    {PythonNaming.Constant(value.Name)} = {number}");
            WriteSummary(code, value.Summary);
        }
        _ = code.AppendLine().AppendLine();
    }

    private static void WriteSummary(CodeBuilder code, string summary)
    {
        if (summary.Length > 0)
        {
            _ = code.AppendLine($"    \"\"\"{Escape(summary)}\"\"\"");
        }
    }

    private static string Escape(string summary)
    {
        string text = summary.Replace("\\", "\\\\", StringComparison.Ordinal).Replace("\"\"\"", "\\\"\\\"\\\"", StringComparison.Ordinal);
        return text.EndsWith('"') ? text[..^1] + "\\\"" : text;
    }

    private static void WriteStructure(CodeBuilder code, WireType.Composite composite, bool isFrozen)
    {
        string name = composite.Name;
        _ = code.AppendLine($"@dataclass({(isFrozen ? "frozen=True, " : "")}slots=True)\nclass {name}:");
        if (composite.Summary.Length > 0)
        {
            WriteSummary(code, composite.Summary);
            _ = code.AppendLine();
        }
        foreach (WireField field in composite.Fields.Where(f => !f.IsPadding))
        {
            WriteMember(code, field, PythonTypeMapper.Default(field.Type));
        }

        _ = code.AppendLine("\n    def _write(self, w: _Writer) -> None:");
        foreach (WireField field in composite.Fields)
        {
            _ = code.AppendLine(field.Type is WireType.Padding padding
                ? $"        w.skip({padding.Size})"
                : $"        {PythonTypeMapper.Write(field.Type, $"self.{PythonNaming.Member(field.Name)}")}");
        }

        // Arguments are evaluated in the order they are written.
        _ = code.AppendLine($"""

                @classmethod
                def _read(cls, r: _Reader) -> {name}:
                    return cls(
            """);
        for (int i = 0; i < composite.Fields.Count; i++)
        {
            WireField field = composite.Fields[i];
            if (!field.IsPadding)
            {
                string read = PythonTypeMapper.Read(field.Type);
                string value = composite.Fields.ElementAtOrDefault(i + 1)?.Type is WireType.Padding padding
                    ? $"r.skip_after({read}, {padding.Size})"
                    : read;
                _ = code.AppendLine($"            {PythonNaming.Member(field.Name)}={value},");
            }
        }
        _ = code.AppendLine("        )").AppendLine().AppendLine();
    }

    private static void WriteMember(CodeBuilder code, WireField field, string value)
    {
        _ = code.AppendLine($"    {PythonNaming.Member(field.Name)}: {PythonTypeMapper.Name(field.Type)} = {value}");
        WriteSummary(code, field.Summary);
    }

    private static void WritePacket(CodeBuilder code, PacketSchema packet)
    {
        string name = packet.Name;
        string size = $"{name}: {(packet.IsVariable ? "at least " : "")}{packet.MinimumSize} bytes, opcode 0x{packet.Opcode:X4}.";
        _ = code.AppendLine($"@dataclass(slots=True)\nclass {name}:");
        _ = packet.Summary.Length == 0
            ? code.AppendLine($"    \"\"\"{size}\"\"\"")
            : code.AppendLine($"    \"\"\"{Escape(packet.Summary + "\n\n    " + size)}\n    \"\"\"");
        _ = code.AppendLine($""""

                OPCODE: ClassVar[int] = 0x{packet.Opcode:X4}
                MIN_SIZE: ClassVar[int] = {packet.MinimumSize}
                """Size in bytes{(packet.IsVariable ? " when every variable member is empty" : "")}."""

            """");
        foreach (WireField field in packet.Fields)
        {
            // The header can only be given by name: the first argument is the first member of the contract.
            WriteMember(code, field, field.IsHeader
                ? $"field(default_factory=lambda: PacketHeader({name}.OPCODE), kw_only=True)"
                : PythonTypeMapper.Default(field.Type));
        }

        _ = code.AppendLine(""""

                def encode(self) -> bytes:
                    """Returns the packet as it travels. Raises a ValueError when a member does not fit into its type."""
                    w = _Writer()
            """");
        foreach (WireField field in packet.Fields)
        {
            _ = code.AppendLine($"        {PythonTypeMapper.Write(field.Type, $"self.{PythonNaming.Member(field.Name)}")}");
        }

        _ = code.AppendLine($""""
                    return w.finish()

                @classmethod
                def decode(cls, data: bytes) -> {name}:
                    """Reads the packet in `data`. Raises a ValueError when it is malformed, or when anything follows it."""
                    r = _Reader(data)
                    packet = cls(
            """");
        foreach (WireField field in packet.Fields)
        {
            _ = code.AppendLine($"            {PythonNaming.Member(field.Name)}={PythonTypeMapper.Read(field.Type)},");
        }
        _ = code.AppendLine("""
                    )
                    r.end()
                    return packet


            """);
    }

    private static void WriteAnyPacket(CodeBuilder code, IReadOnlyList<PacketSchema> packets)
    {
        if (packets.Count == 0)
        {
            return;
        }

        _ = code.AppendLine($$""""
            AnyPacket: TypeAlias = Union[
            {{string.Join('\n', packets.Select(p => $"    {p.Name},"))}}
            ]
            """Any of the packets that have an opcode."""

            _DECODERS: dict[int, Callable[[bytes], AnyPacket]] = {
            {{string.Join('\n', packets.Select(p => $"    {p.Name}.OPCODE: {p.Name}.decode,"))}}
            }


            def decode_packet(data: bytes) -> AnyPacket | None:
                """Reads the packet in `data`, whichever it is. Returns None when the opcode is that of no packet here."""
                decode = _DECODERS.get(PacketHeader.decode(data).opcode)
                return None if decode is None else decode(data)
            """");
    }
}
