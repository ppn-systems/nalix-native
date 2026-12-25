// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;
using NxProto.Infrastructure.Generators.Rust;
using Xunit;

namespace NxProto.Tests.Infrastructure;

public sealed class RustCodecGeneratorTests
{
    private readonly RustCodecGenerator _generator = new();

    [Fact]
    public void Generate_ProducesModuleAndTests() => Assert.Equal(
        ["src/packets.rs", "src/packets_client.rs", "src/packets_tests.rs"],
        _generator.Generate([Packets.Create("Sample", 1)]).Select(f => f.Path));

    [Fact]
    public void Fields_WithReservedNames_AreEscaped()
    {
        string module = Packets.Generate(_generator, "src/packets.rs", Packets.Create("Directive", 0x0102,
            ("Type", new WireType.Scalar(ScalarKind.UInt8)), ("Match", Packets.Int32), ("Self", Packets.Int32)));

        Assert.Contains("    pub r#type: u8,", module, StringComparison.Ordinal);
        Assert.Contains("    pub r#match: i32,", module, StringComparison.Ordinal);
        Assert.Contains("    pub self_: i32,", module, StringComparison.Ordinal); // r#self does not exist
    }

    [Fact]
    public void TheClient_LearnsWhichPacketsEndAStream()
    {
        string module = Packets.Generate(_generator, "src/packets_client.rs",
            Packets.Create("Query", 1),
            Packets.Create("Item", 2, ("IsEndOfStream", new WireType.Scalar(ScalarKind.Bool))));

        Assert.EndsWith("nalix::packet_messages! {\n    Query,\n    ; stream:\n    Item,\n}\n", module, StringComparison.Ordinal);
    }

    [Fact]
    public void TheClient_LearnsWhichPacketsHaveATerminator()
    {
        WireType flag = new WireType.Scalar(ScalarKind.Bool);
        PacketSchema query = Packets.Create("Query", 1);
        PacketSchema item = Packets.Create("Item", 2, ("IsEndOfStream", flag));
        PacketSchema page = Packets.Create("Page", 3, ("IsEndOfStream", flag), ("IsTerminator", flag));

        Assert.EndsWith("nalix::packet_messages! {\n    Query,\n    ; stream:\n    Item,\n    ; stream_terminated:\n    Page,\n}\n",
            Packets.Generate(_generator, "src/packets_client.rs", page, query, item), StringComparison.Ordinal);
        Assert.EndsWith("nalix::packet_messages! {\n    Query,\n    ; stream_terminated:\n    Page,\n}\n",
            Packets.Generate(_generator, "src/packets_client.rs", query, page), StringComparison.Ordinal);
    }

    [Fact]
    public void AnyPacket_HoldsThoseWithAnOpcode()
    {
        string module = Packets.Generate(_generator, "src/packets.rs", Packets.Create("Known", 1), Packets.Create("Free", 0));

        Assert.Contains("pub enum AnyPacket {\n    Known(Known),\n}", module, StringComparison.Ordinal);
        Assert.DoesNotContain("AnyPacket", Packets.Generate(_generator, "src/packets.rs", Packets.Create("Free", 0)), StringComparison.Ordinal);
    }

    [Fact]
    public void Enums_AreNumbersWithNames()
    {
        string module = Packets.Generate(_generator, "src/packets.rs",
            Packets.Create("Probe", 1, ("Color", Packets.Enumeration("Color", "None", "DarkRed"))));

        Assert.Contains("pub struct Color(pub u16);", module, StringComparison.Ordinal);
        Assert.Contains("    pub const DARK_RED: Self = Self(1);", module, StringComparison.Ordinal);
    }

    [Fact]
    public void Alloc_IsNeededOnlyForCollections()
    {
        string flat = Packets.Generate(_generator, "src/packets.rs", Packets.Create("Flat", 1, ("Value", Packets.Int32)));
        string lists = Packets.Generate(_generator, "src/packets.rs", Packets.Create("Lists", 1, ("Tags", new WireType.Sequence(new WireType.Text()))));

        Assert.DoesNotContain("alloc", flat, StringComparison.Ordinal);
        Assert.Contains("#[derive(Debug, Clone, Copy, PartialEq)]", flat, StringComparison.Ordinal);
        Assert.Contains("extern crate alloc;", lists, StringComparison.Ordinal);
        Assert.Contains("    pub tags: Vec<String>,", lists, StringComparison.Ordinal);
    }
}
