// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;
using NxProto.Infrastructure.Generators.TypeScript;

namespace NxProto.Tests.Conformance.Drivers;

/// <summary>
/// Writes the TypeScript program that <see cref="WireConformance"/> talks to.
/// </summary>
internal static class TypeScriptDriver
{
    public static string Create(IReadOnlyList<PacketSchema> packets) => $$"""
        import assert from 'node:assert/strict';
        import { readFileSync } from 'node:fs';
        import * as packets from './packets.ts';

        const hex = (data: Uint8Array): string => Buffer.from(data).toString('hex').toUpperCase();
        const items = <T>(all: Iterable<T>, print: (item: T) => string): string => '[' + [...all].map((v) => print(v) + ',').join('') + ']';
        const float = (v: number): string => String(new Uint32Array(new Float32Array([v]).buffer)[0]);
        const double = (v: number): string => String(new BigUint64Array(new Float64Array([v]).buffer)[0]);
        const moment = (v: Date): string => {
          const { ticks, kind } = v as packets.DateTime;
          assert.equal(new Date(v).getTime(), packets.DateTime.from(new Date(v)).getTime());
          return String(BigInt.asIntN(64, (BigInt(kind) << 62n) | ticks));
        };
        const zoned = (v: Date): string => {
          const { ticks, offsetMinutes } = v as packets.DateTimeOffset;
          return `${ticks}@${offsetMinutes}`;
        };

        {{string.Concat(PacketSchema.TypesIn(packets).OfType<WireType.Composite>()
            .Select(c => $"const print{c.Name} = (v: packets.{c.Name}): string => {PrintFields(c.Fields)};\n"))}}
        type Packet = { encode(): Uint8Array };
        const types: Record<string, { decode(raw: Uint8Array): Packet; print(v: any): string }> = {
        {{string.Concat(packets.Select(p => $"  {p.Name}: {{ decode: (raw) => packets.{p.Name}.decode(raw), print: (v: packets.{p.Name}) => {PrintFields(p.Fields)} }},\n"))}}};

        const output: string[] = [];
        for (const line of readFileSync(0, 'utf8').split('\n')) {
          if (!line) continue;
          const [action, name, digits] = line.split(' ') as [string, string, string];
          const type = types[name]!;
          const data = new Uint8Array(Buffer.from(digits, 'hex'));
          let packet: Packet | null = null;
          try {
            packet = type.decode(data);
          } catch (error) {
            assert.ok(error instanceof RangeError, String(error));
          }
          if (action !== 's') {
            output.push(packet ? 'ok' : 'bad');
          } else if (!packet) {
            output.push('refused', '');
          } else {
            output.push(type.print(packet), hex(packet.encode()));
            for (let i = 0; data.length < 2000 && i < data.length; i++) {
              assert.throws(() => type.decode(data.subarray(0, i)), RangeError);
            }
          }
        }
        process.stdout.write(output.join('\n') + '\n');
        """;

    private static string PrintFields(IEnumerable<WireField> fields) => "`(" + string.Concat(fields.Where(f => !f.IsPadding)
        .Select(f => $"{f.Name}=${{{Print(f.Type, "v." + TypeScriptTypeMapper.Property(f.Name))}}};")) + ")`";

    private static string Print(WireType type, string v) => type switch
    {
        WireType.Header => $"[{v}.opcode, {v}.flags, {v}.priority, {v}.sequenceId].join('/')",
        WireType.Scalar { Kind: ScalarKind.Bool } => $"({v} ? '1' : '0')",
        WireType.Scalar { Kind: ScalarKind.Single } => $"float({v})",
        WireType.Scalar { Kind: ScalarKind.Double } => $"double({v})",
        WireType.Scalar { Kind: ScalarKind.Int128 or ScalarKind.UInt128 } => $"hex({v})",
        WireType.Scalar => $"String({v})",
        WireType.Enumeration enumeration => Print(enumeration.Number, v),
        WireType.Opaque { Kind: OpaqueKind.DateTime } => $"moment({v})",
        WireType.Opaque { Kind: OpaqueKind.DateTimeOffset } => $"zoned({v})",
        WireType.Opaque { Kind: OpaqueKind.Guid } => v,
        WireType.Opaque => $"hex({v})",
        WireType.Text => $"('x' + hex(Buffer.from({v})))",
        WireType.Binary => $"items({v}, String)",
        WireType.Sequence sequence => $"items({v}, (v) => {Print(sequence.Element, "v")})",
        WireType.Map map => $"items({v}, ([k, v]) => {Print(map.Key, "k")} + ':' + {Print(map.Value, "v")})",
        WireType.Nullable nullable => $"({v} === null ? 'none' : {Print(nullable.Value, v)})",
        WireType.Composite composite => $"print{composite.Name}({v})",
        _ => throw new NotSupportedException(type.ToString())
    };
}
