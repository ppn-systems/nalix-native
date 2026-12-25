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
        Assert.Contains("public clientEphemeral: Uint8Array;", module, StringComparison.Ordinal);
        Assert.Contains("constructor(init: PacketInit<SessionInit> = {})", module, StringComparison.Ordinal);
        Assert.Contains("this.clientEphemeral = init.clientEphemeral ?? new Uint8Array(32);", module, StringComparison.Ordinal);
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

        Assert.Contains($"public items: {expected}[];", module, StringComparison.Ordinal);
    }

    [Fact]
    public void AnyPacket_HoldsThoseWithAnOpcode()
    {
        string module = Packets.Generate(_generator, "src/packets.ts", Packets.Create("Known", 1), Packets.Create("Free", 0));

        Assert.Contains("export type AnyPacket =\n  | Known;", module, StringComparison.Ordinal);
        Assert.Contains("    case Known.OPCODE: return Known.decode(data);\n    default: return undefined;", module, StringComparison.Ordinal);
        Assert.DoesNotContain("AnyPacket", Packets.Generate(_generator, "src/packets.ts", Packets.Create("Free", 0)), StringComparison.Ordinal);
    }

    [Fact]
    public void NullableFields_StartAsNull()
    {
        PacketSchema packet = Packets.Create("Probe", 1, ("Maybe", new WireType.Nullable(Packets.Int32)));

        string module = Packets.Generate(_generator, "src/packets.ts", packet);
        Assert.Contains("public maybe: number | null;", module, StringComparison.Ordinal);
        Assert.Contains("this.maybe = init.maybe ?? null;", module, StringComparison.Ordinal);
    }

    [Fact]
    public void Enums_WithoutAValueForZero_StillStartAtZero()
    {
        WireType.Enumeration large = new("Large", new WireType.Scalar(ScalarKind.UInt64), [new WireEnumValue("Most", ulong.MaxValue)]);
        string module = Packets.Generate(_generator, "src/packets.ts",
            Packets.Create("Probe", 1, ("Color", Packets.Enumeration("Color", "None", "Red")), ("Large", large)));

        Assert.Contains("  Red: 1,\n} as const;\nexport type Color = (typeof Color)[keyof typeof Color];", module, StringComparison.Ordinal);
        Assert.Contains("this.color = init.color ?? Color.None;", module, StringComparison.Ordinal);
        Assert.Contains("  Most: 18446744073709551615n,", module, StringComparison.Ordinal);
        Assert.Contains("this.large = init.large ?? 0n as bigint as Large;", module, StringComparison.Ordinal);
    }

    [Fact]
    public void OnlyWhatPacketsUse_IsGenerated()
    {
        string module = Packets.Generate(_generator, "src/packets.ts", Packets.Create("Sample", 1, ("Value", Packets.Int32)));

        Assert.DoesNotContain("DateTime", module, StringComparison.Ordinal);
        Assert.DoesNotContain("Guid", module, StringComparison.Ordinal);
    }
}
