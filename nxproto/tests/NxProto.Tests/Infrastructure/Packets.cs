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

    public static PacketSchema Create(string name, ushort opcode, params (string Name, WireType Type)[] fields)
        => new(name, opcode, [PacketField.Header, .. fields.Select(f => new PacketField(f.Name, f.Type))]);

    public static string Generate(ICodecGenerator generator, string path, params PacketSchema[] packets)
        => generator.Generate(packets).Single(f => f.Path == path).Content;
}
