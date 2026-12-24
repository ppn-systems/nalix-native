// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain;
using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;
using NxProto.Infrastructure.Generators.C;
using Xunit;

namespace NxProto.Tests.Infrastructure;

public sealed class CCodecGeneratorTests
{
    private readonly CCodecGenerator _generator = new();

    [Fact]
    public void Generate_ProducesHeaderSourceAndTest() => Assert.Equal(
        ["include/packets.h", "src/packets.c", "include/packets_client.h", "src/packets_client.c", "tests/packets_test.c"],
        _generator.Generate([Packets.Create("Sample", 1)]).Select(f => f.Path));

    [Fact]
    public void Header_DeclaresPacketsAndIsUsableFromCpp()
    {
        string header = Packets.Generate(_generator, "include/packets.h", Packets.Create("Sample", 0x0101, ("Value", Packets.Int32)));

        Assert.Contains("extern \"C\" {", header, StringComparison.Ordinal);
        Assert.Contains("#define SAMPLE_OPCODE 0x0101U", header, StringComparison.Ordinal);
        Assert.Contains("#define SAMPLE_MIN_SIZE 10", header, StringComparison.Ordinal);
        Assert.Contains("    int32_t value;", header, StringComparison.Ordinal);
    }

    [Fact]
    public void Free_ExistsOnlyForPacketsThatOwnMemory()
    {
        string header = Packets.Generate(_generator, "include/packets.h",
            Packets.Create("Flat", 1, ("Value", Packets.Int32)),
            Packets.Create("Lists", 2, ("Scores", new WireType.Sequence(Packets.Int32)), ("Tags", new WireType.Sequence(new WireType.Text()))));

        Assert.Contains("    Int32Array scores;", header, StringComparison.Ordinal);
        Assert.Contains("    TextArray tags;", header, StringComparison.Ordinal);
        Assert.Contains("void lists_free(Lists* pkt);", header, StringComparison.Ordinal);
        Assert.DoesNotContain("flat_free", header, StringComparison.Ordinal);
    }

    [Fact]
    public void Enums_AreConstantsOfTheirNumberType()
    {
        WireType.Enumeration large = new("Large", new WireType.Scalar(ScalarKind.UInt32), [new WireEnumValue("Most", uint.MaxValue)]);
        string header = Packets.Generate(_generator, "include/packets.h",
            Packets.Create("Probe", 1, ("Color", Packets.Enumeration("Color", "None", "DarkRed")), ("Large", large)));

        Assert.Contains("typedef uint16_t Color;\nenum {\n    COLOR_NONE = 0,\n    COLOR_DARK_RED = 1\n};", header, StringComparison.Ordinal);
        Assert.Contains("#define LARGE_MOST ((Large)4294967295LL)", header, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData("Size", "Max", "Size.Max: 'SIZE_MAX' is taken in the generated code")]
    [InlineData("Uint8", "Max", "Uint8.Max: 'UINT8_MAX' is taken in the generated code")]
    [InlineData("Probe", "Opcode", "Probe.Opcode and Probe: 'PROBE_OPCODE' is taken in the generated code")]
    public void ConstantsThatAreTaken_AreRefused(string name, string value, string problem)
    {
        PacketSchema packet = Packets.Create(name == "Probe" ? "Probe" : "Other", 1, ("Value", Packets.Enumeration(name, value)));

        InvalidContractException error = Assert.Throws<InvalidContractException>(() => CNamingCheck(packet));
        Assert.Equal(problem, Assert.Single(error.Problems));
    }

    // Without the check for types, which refuses some of them earlier.
    private static void CNamingCheck(PacketSchema packet) => CNaming.CheckConstants([packet]);

    [Fact]
    public void Names_AreSnakeCaseAndNotReserved()
    {
        string header = Packets.Generate(_generator, "include/packets.h", Packets.Create("ChatMessage", 1,
            ("Class", Packets.Int32), ("SentAt", Packets.Int32), ("HTTPPort", Packets.Int32)));

        Assert.Contains("#define CHAT_MESSAGE_OPCODE 0x0001U", header, StringComparison.Ordinal);
        Assert.Contains("size_t chat_message_encode(const ChatMessage* pkt,", header, StringComparison.Ordinal);
        Assert.Contains("    int32_t class_;", header, StringComparison.Ordinal);
        Assert.Contains("    int32_t sent_at;", header, StringComparison.Ordinal);
        Assert.Contains("    int32_t http_port;", header, StringComparison.Ordinal);
    }

    [Fact]
    public void AnyPacket_HoldsThoseWithAnOpcode()
    {
        string header = Packets.Generate(_generator, "include/packets.h", Packets.Create("Known", 1), Packets.Create("Free", 0));

        Assert.Contains("    union {\n        Known known;\n    } value;\n} AnyPacket;", header, StringComparison.Ordinal);
        Assert.DoesNotContain("AnyPacket", Packets.Generate(_generator, "include/packets.h", Packets.Create("Free", 0)), StringComparison.Ordinal);
    }

    [Fact]
    public void Header_DeclaresOnlyTheTypesInUse()
    {
        string header = Packets.Generate(_generator, "include/packets.h",
            Packets.Create("File", 1, ("Id", new WireType.Opaque(OpaqueKind.Guid)), ("Data", new WireType.Binary())));

        Assert.Contains("} Guid;", header, StringComparison.Ordinal);
        Assert.Contains("    ByteArray data;", header, StringComparison.Ordinal);
        Assert.All(["Text", "Decimal", "Int128", "Int32Array"], name => Assert.DoesNotContain(name, header, StringComparison.Ordinal));
    }
}
