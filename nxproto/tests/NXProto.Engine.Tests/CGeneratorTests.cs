// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NXProto.Core.Models;
using NXProto.Engine.Generators.C;
using Xunit;

namespace NXProto.Engine.Tests;

public sealed class CGeneratorTests
{
    private readonly CGenerator _generator = new();

    [Fact]
    public void Generate_ProducesHeaderSourceAndTest() => Assert.Equal(
        ["include/packets.h", "src/packets.c", "tests/packet_test.c"],
        _generator.Generate([Packets.Create("Sample", 1)]).Select(f => f.RelativePath + f.FileName));

    [Fact]
    public void Header_DeclaresPacketsAndIsUsableFromCpp()
    {
        string header = Packets.Generate(_generator, "packets.h", Packets.Create("Sample", 0x0101, ("Value", Packets.Int32)));

        Assert.Contains("extern \"C\" {", header, StringComparison.Ordinal);
        Assert.Contains("#define PACKET_SAMPLE_OPCODE 0x0101U", header, StringComparison.Ordinal);
        Assert.Contains("#define SAMPLE_SIZE 10", header, StringComparison.Ordinal);
        Assert.Contains("    int32_t Value;", header, StringComparison.Ordinal);
    }

    [Fact]
    public void Free_ExistsOnlyForPacketsThatOwnMemory()
    {
        string header = Packets.Generate(_generator, "packets.h",
            Packets.Create("Flat", 1, ("Value", Packets.Int32)),
            Packets.Create("Lists", 2, ("Scores", new WireType.Sequence(Packets.Int32)), ("Tags", new WireType.Sequence(new WireType.Text()))));

        Assert.Contains("    Int32Array Scores;", header, StringComparison.Ordinal);
        Assert.Contains("    StringArray Tags;", header, StringComparison.Ordinal);
        Assert.Contains("void lists_free(Lists* pkt);", header, StringComparison.Ordinal);
        Assert.DoesNotContain("flat_free", header, StringComparison.Ordinal);
    }
}
