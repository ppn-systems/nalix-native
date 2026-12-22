// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;
using NxProto.Infrastructure.Generators.TypeScript;
using Xunit;

namespace NxProto.Tests.Infrastructure;

public sealed class TypeScriptCodecGeneratorTests
{
    private readonly TypeScriptCodecGenerator _generator = new();

    [Fact]
    public void Generate_ProducesModuleAndTests() => Assert.Equal(
        ["src/packets.ts", "tests/packets.test.ts"],
        _generator.Generate([Packets.Create("Sample", 1)]).Select(f => f.Path));

    [Fact]
    public void Packets_AreClassesWithCodec()
    {
        string module = Packets.Generate(_generator, "src/packets.ts",
            Packets.Create("SessionInit", 0, ("ClientEphemeral", new WireType.Opaque(OpaqueKind.Bytes32))));

        Assert.Contains("export class SessionInit {", module, StringComparison.Ordinal);
        Assert.Contains("public static readonly OPCODE: number = 0x0000;", module, StringComparison.Ordinal);
        Assert.Contains("public static readonly MIN_SIZE: number = 38;", module, StringComparison.Ordinal);
        Assert.Contains("public clientEphemeral: Uint8Array = new Uint8Array(32);", module, StringComparison.Ordinal);
        Assert.Contains("public encode(): Uint8Array", module, StringComparison.Ordinal);
        Assert.Contains("public static decode(raw: Uint8Array | ArrayBuffer): SessionInit", module, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData(ScalarKind.Bool, "boolean")]
    [InlineData(ScalarKind.Int32, "number")]
    [InlineData(ScalarKind.Double, "number")]
    [InlineData(ScalarKind.Int64, "bigint")]
    [InlineData(ScalarKind.UInt64, "bigint")]
    [InlineData(ScalarKind.Int128, "Uint8Array")]
    public void Sequences_AreArraysOfTheirElement(ScalarKind kind, string expected)
    {
        string module = Packets.Generate(_generator, "src/packets.ts",
            Packets.Create("Probe", 1, ("Items", new WireType.Sequence(new WireType.Scalar(kind)))));

        Assert.Contains($"public items: {expected}[] = [];", module, StringComparison.Ordinal);
    }

    [Fact]
    public void NullableFields_StartAsNull()
    {
        PacketSchema packet = new("Probe", 1, [PacketField.Header, new PacketField("Maybe", Packets.Int32, IsNullable: true)]);

        Assert.Contains("public maybe: number | null = null;", Packets.Generate(_generator, "src/packets.ts", packet), StringComparison.Ordinal);
    }
}
