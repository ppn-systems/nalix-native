// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;
using NxProto.Infrastructure.Generators.Rust;

namespace NxProto.Tests.Conformance.Drivers;

/// <summary>
/// Writes the Rust program that <see cref="WireConformance"/> talks to.
/// </summary>
internal static class RustDriver
{
    public static string Create(IReadOnlyList<PacketSchema> packets)
    {
        string structures = string.Concat(PacketSchema.TypesIn(packets).OfType<WireType.Composite>()
            .Select(c => $"fn print_{Function(c.Name)}(v: &{c.Name}) {{\n{PrintFields(c.Fields)}\n}}\n\n"));
        return $$"""
            mod packets;

            use packets::*;

            fn hex(data: &[u8]) {
                for byte in data {
                    print!("{byte:02X}");
                }
            }

            fn items<T>(items: &[T], print: impl Fn(&T)) {
                print!("[");
                for item in items {
                    print(item);
                    print!(",");
                }
                print!("]");
            }

            fn moment(data: &[u8; 16]) {
                let ticks = i64::from_le_bytes(data[..8].try_into().unwrap());
                print!("{ticks}@{}", i16::from_le_bytes([data[8], data[9]]));
            }

            {{structures}}{{string.Join("\n", packets.Select(PrintPacket))}}

            fn main() {
                for line in std::io::stdin().lines() {
                    let line = line.unwrap();
                    let parts: Vec<&str> = line.split(' ').collect();
                    let data: Vec<u8> = (0..parts[2].len()).step_by(2).map(|i| u8::from_str_radix(&parts[2][i..i + 2], 16).unwrap()).collect();
                    match (parts[0], parts[1]) {
            {{string.Concat(packets.Select(p => $"""
                            ("s", "{p.Name}") => show_{Function(p.Name)}(&data),
                            (_, "{p.Name}") => println!("{"{}"}", if {p.Name}::decode(&data).is_ok() {"{ \"ok\" } else { \"bad\" }"}),

                """))}}            _ => unreachable!(),
                    }
                }
            }
            """;
    }

    private static string PrintPacket(PacketSchema packet) => $$"""
        fn show_{{Function(packet.Name)}}(data: &[u8]) {
            let pkt = match {{packet.Name}}::decode(data) {
                Ok(pkt) => pkt,
                Err(_) => return println!("refused\n"),
            };
            let v = &pkt;
        {{PrintFields(packet.Fields)}}
            println!();
            let mut out = vec![0; data.len()];
            assert_eq!(pkt.encode(&mut out), Ok(data.len()));
            hex(&out);
            println!();
            assert_eq!(pkt.encode(&mut out[1..]), Err(PacketError::BufferTooSmall));
            for i in 0..if data.len() < 2000 { data.len() } else { 0 } {
                assert_eq!({{packet.Name}}::decode(&data[..i]), Err(PacketError::BufferTooSmall));
            }
        }
        """;

    private static string PrintFields(IEnumerable<WireField> fields) => "    print!(\"(\");\n"
        + string.Concat(fields.Where(f => !f.IsPadding)
            .Select(f => $"    print!(\"{f.Name}=\"); {Print(f.Type, "&v." + RustNaming.Field(f.Name))}; print!(\";\");\n"))
        + "    print!(\")\");";

    private static string Print(WireType type, string v) => type switch
    {
        WireType.Header => $"{{ let h = {v}; print!(\"{{}}/{{}}/{{}}/{{}}\", h.opcode, h.flags, h.priority, h.sequence_id) }}",
        WireType.Scalar { Kind: ScalarKind.Bool } => $"print!(\"{{}}\", *{v} as u8)",
        WireType.Scalar { Kind: ScalarKind.Single or ScalarKind.Double } => $"print!(\"{{}}\", ({v}).to_bits())",
        WireType.Scalar { Kind: ScalarKind.Int128 or ScalarKind.UInt128 } => $"hex(&({v}).to_le_bytes())",
        WireType.Scalar => $"print!(\"{{}}\", {v})",
        WireType.Opaque { Kind: OpaqueKind.DateTimeOffset } => $"moment({v})",
        WireType.Opaque => $"hex({v})",
        WireType.Text => $"{{ print!(\"x\"); hex(({v}).as_bytes()) }}",
        WireType.Binary => $"items({v}, |b| print!(\"{{b}}\"))",
        WireType.Sequence sequence => $"items({v}, |v| {Print(sequence.Element, "v")})",
        WireType.Map map => $"items({v}, |(k, v)| {{ {Print(map.Key, "k")}; print!(\":\"); {Print(map.Value, "v")} }})",
        WireType.Nullable nullable => $"match {v} {{ Some(v) => {Print(nullable.Value, "v")}, None => print!(\"none\") }}",
        WireType.Composite composite => $"print_{Function(composite.Name)}({v})",
        _ => throw new NotSupportedException(type.ToString())
    };

    private static string Function(string name) => name.ToLowerInvariant();
}
