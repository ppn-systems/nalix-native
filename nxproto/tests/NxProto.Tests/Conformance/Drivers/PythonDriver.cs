// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;
using NxProto.Infrastructure.Generators.Python;

namespace NxProto.Tests.Conformance.Drivers;

/// <summary>
/// Writes the Python program that <see cref="WireConformance"/> talks to.
/// </summary>
internal static class PythonDriver
{
    public static string Create(IReadOnlyList<PacketSchema> packets) => $$"""
        import struct
        import sys

        import packets


        def digits(data):
            return data.hex().upper()


        def items(values, show):
            return "[" + "".join(show(v) + "," for v in values) + "]"


        def number(value, size):
            return digits(value.to_bytes(size, "little", signed=value < 0))


        def bits(value, floating, integer):
            return str(struct.unpack(integer, struct.pack(floating, value))[0])


        def decimal(value):
            sign, figures, exponent = value.as_tuple()
            return number(int("".join(map(str, figures))), 12) + number(sign << 31 | -exponent << 16, 4)


        # As .NET holds it: its kind in the upper two bits.
        def moment(value):
            return str(struct.unpack("<q", struct.pack("<Q", value.kind << 62 | value.ticks))[0])


        def zoned(value):
            return f"{value.ticks}@{round(value.utcoffset().total_seconds() / 60)}"


        {{string.Concat(PacketSchema.TypesIn(packets).OfType<WireType.Composite>()
            .Select(c => $"def show_{c.Name}(v):\n    return {ShowFields(c.Fields)}\n\n\n"))}}SHOW = {
        {{string.Concat(packets.Select(p => $"    \"{p.Name}\": lambda v: {ShowFields(p.Fields)},\n"))}}}


        def attempt(decode, data):
            try:
                return decode(data), "ok"
            except ValueError as error:
                # Nalix copies a decimal and a moment without looking. Those that no .NET program can have are refused here.
                is_malformed = "packet:" in str(error) or isinstance(error, UnicodeDecodeError)
                return None, "bad" if is_malformed else "not a value of .NET"


        for line in sys.stdin:
            action, name, text = line.split()
            decode = getattr(packets, name).decode
            data = bytes.fromhex(text)
            packet, verdict = attempt(decode, data)
            if action != "s":
                print(verdict)
            elif packet is None:
                print("refused\n")
            else:
                print(SHOW[name](packet))
                print(digits(packet.encode()))
                assert packet == decode(packet.encode()) == packets.decode_packet(data)
                # The generated tests try every size.
                for size in range(0, len(data), 1 + len(data) // 20):
                    assert attempt(decode, data[:size]) == (None, "bad")
        """;

    private static string ShowFields(IEnumerable<WireField> fields) => "\"(\" + " + string.Concat(fields.Where(f => !f.IsPadding)
        .Select(f => $"\"{f.Name}=\" + {Show(f.Type, "v." + PythonNaming.Member(f.Name))} + \";\" + ")) + "\")\"";

    private static string Show(WireType type, string v) => type switch
    {
        WireType.Header => $"f\"{{{v}.opcode}}/{{{v}.flags}}/{{{v}.priority}}/{{{v}.sequence_id}}\"",
        WireType.Scalar { Kind: ScalarKind.Bool } => $"(\"1\" if {v} else \"0\")",
        WireType.Scalar { Kind: ScalarKind.Single } => $"bits({v}, \"<f\", \"<I\")",
        WireType.Scalar { Kind: ScalarKind.Double } => $"bits({v}, \"<d\", \"<Q\")",
        WireType.Scalar { Kind: ScalarKind.Int128 or ScalarKind.UInt128 } => $"number({v}, 16)",
        WireType.Scalar => $"str({v})",
        WireType.Enumeration => $"str({v}.value)",
        WireType.Opaque { Kind: OpaqueKind.DateTime } => $"moment({v})",
        WireType.Opaque { Kind: OpaqueKind.DateTimeOffset } => $"zoned({v})",
        WireType.Opaque { Kind: OpaqueKind.Guid } => $"str({v})",
        WireType.Opaque { Kind: OpaqueKind.Decimal } => $"decimal({v})",
        WireType.Opaque => $"digits({v})",
        WireType.Text => $"\"x\" + digits({v}.encode())",
        WireType.Binary => $"items({v}, str)",
        WireType.Sequence sequence => $"items({v}, lambda v: {Show(sequence.Element, "v")})",
        WireType.Map map => $"items({v}.items(), lambda v: {Show(map.Key, "v[0]")} + \":\" + {Show(map.Value, "v[1]")})",
        WireType.Nullable nullable => $"(\"none\" if {v} is None else {Show(nullable.Value, v)})",
        WireType.Composite composite => $"show_{composite.Name}({v})",
        _ => throw new NotSupportedException(type.ToString())
    };
}
