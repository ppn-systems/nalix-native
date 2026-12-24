// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;
using Xunit;

namespace NxProto.Tests.Domain;

public sealed class PacketSchemaTests
{
    private static readonly WireType s_int32 = new WireType.Scalar(ScalarKind.Int32);

    [Fact]
    public void MinimumSize_OfAFixedPacket_IsItsSize()
    {
        PacketSchema schema = Create(new("Id", s_int32), new("Value", new WireType.Scalar(ScalarKind.Int64)));

        Assert.Equal(6 + 4 + 8, schema.MinimumSize);
        Assert.False(schema.IsVariable);
    }

    [Fact]
    public void MinimumSize_OfVariableFields_IsTheirPrefix()
    {
        PacketSchema schema = Create(
            new("Text", new WireType.Text()),
            new("Keys", new WireType.Sequence(new WireType.Opaque(OpaqueKind.Bytes32))),
            new("Maybe", new WireType.Nullable(s_int32)));

        Assert.Equal(6 + 4 + 4 + 1, schema.MinimumSize);
        Assert.True(schema.IsVariable);
    }

    [Fact]
    public void AMissingName_IsRefused() => Assert.Throws<ArgumentException>(() => new PacketSchema(" ", 1, []));

    [Fact]
    public void SharedNames_AreRefused()
    {
        ArgumentException error = Assert.Throws<ArgumentException>(() => Create(new("A", s_int32), new("A", s_int32)));

        Assert.Contains("several fields named 'A'", error.Message, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData(false, false, "Value")]
    [InlineData(true, false, "IsEndOfStream")]
    [InlineData(true, true, "IsTerminator", "IsEndOfStream")]
    [InlineData(false, false, "IsTerminator")]
    public void Streams_AreToldByTheNamesOfTheirFlags(bool endsStream, bool hasTerminator, params string[] flags)
    {
        PacketSchema schema = Create([.. flags.Select(f => new WireField(f, new WireType.Scalar(ScalarKind.Bool)))]);
        Assert.Equal((endsStream, hasTerminator), (schema.EndsStream, schema.HasTerminator));
        Assert.False(Create([.. flags.Select(f => new WireField(f, s_int32))]).EndsStream);
    }

    [Fact]
    public void FreeOpcodes_AreUnused()
    {
        Assert.Equal(0xFFFF, PacketSchema.FindFreeOpcode([]));
        Assert.Equal(0xFFFD, PacketSchema.FindFreeOpcode([new("A", 0xFFFF, []), new("B", 0xFFFE, []), new("C", 1, [])]));
    }

    private static PacketSchema Create(params WireField[] fields) => new("Test", 0x1000, [WireField.Header, .. fields]);
}
