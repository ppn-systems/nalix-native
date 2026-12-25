// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;
using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;

namespace NxProto.Tests.Infrastructure;

/// <summary>
/// Short ways to build a packet and look at what is generated for it.
/// </summary>
internal static class Packets
{
    public static WireType Int32 { get; } = new WireType.Scalar(ScalarKind.Int32);

    public static WireType Enumeration(string name, params string[] values)
        => new WireType.Enumeration(name, new WireType.Scalar(ScalarKind.UInt16), [.. values.Select((v, i) => new WireEnumValue(v, i))]);

    public static PacketSchema Create(string name, ushort opcode, params (string Name, WireType Type)[] fields)
        => new(name, opcode, [WireField.Header, .. fields.Select(f => new WireField(f.Name, f.Type))]);

    /// <summary>Returns a service whose calls send and receive the same packet.</summary>
    public static ServiceSchema CreateService(string name, PacketSchema packet, params string[] calls)
        => new(name, [.. calls.Select(c => new ServiceCall(c, packet, packet, IsStream: false))]);

    /// <summary>Generates packets without services.</summary>
    public static IReadOnlyList<GeneratedFile> Generate(this ICodecGenerator generator, IReadOnlyList<PacketSchema> packets)
        => generator.Generate(packets, []);

    public static string Generate(ICodecGenerator generator, string path, params PacketSchema[] packets)
        => generator.Generate(packets).Single(f => f.Path == path).Content;
}
