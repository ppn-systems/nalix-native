// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NXProto.Core.Contracts;
using NXProto.Core.Models;

namespace NXProto.Engine.Tests;

/// <summary>
/// Short ways to build a packet and look at what is generated for it.
/// </summary>
internal static class Packets
{
    public static WireType Int32 { get; } = new WireType.Scalar(ScalarKind.Int32);

    public static PacketSchema Create(string name, ushort opCode, params (string Name, WireType Type)[] fields)
        => new(name, "Protocol." + name, opCode, [FieldSchema.Header, .. fields.Select((f, i) => new FieldSchema(f.Name, f.Type, i))]);

    public static string Generate(ICodeGenerator generator, string fileName, params PacketSchema[] packets)
        => generator.Generate(packets).Single(f => f.FileName == fileName).Content;
}
