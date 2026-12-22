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
        ["src/packets.rs", "src/packets_tests.rs"],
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
    public void Alloc_IsNeededOnlyForCollections()
    {
        string flat = Packets.Generate(_generator, "src/packets.rs", Packets.Create("Flat", 1, ("Value", Packets.Int32)));
        string lists = Packets.Generate(_generator, "src/packets.rs", Packets.Create("Lists", 1, ("Tags", new WireType.Sequence(new WireType.Text()))));

        Assert.DoesNotContain("alloc", flat, StringComparison.Ordinal);
        Assert.Contains("#[derive(Debug, Clone, Copy, Default, PartialEq)]", flat, StringComparison.Ordinal);
        Assert.Contains("extern crate alloc;", lists, StringComparison.Ordinal);
        Assert.Contains("    pub tags: Vec<String>,", lists, StringComparison.Ordinal);
    }

    [Fact]
    public void LongArrays_GetAHandWrittenDefault()
    {
        string module = Packets.Generate(_generator, "src/packets.rs",
            Packets.Create("Signed", 1, ("Signature", new WireType.Opaque(OpaqueKind.Bytes64))));

        Assert.Contains("impl Default for Signed {", module, StringComparison.Ordinal);
        Assert.Contains("signature: [0; 64],", module, StringComparison.Ordinal);
    }
}
