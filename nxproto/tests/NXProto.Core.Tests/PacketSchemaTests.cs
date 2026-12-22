// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NXProto.Core.Models;
using Xunit;

namespace NXProto.Core.Tests;

public sealed class PacketSchemaTests
{
    private static readonly WireType s_int32 = new WireType.Scalar(ScalarKind.Int32);

    [Fact]
    public void MinimumSize_OfAFixedPacket_IsItsSize()
    {
        PacketSchema schema = Create(new("Id", s_int32, 1), new("Value", new WireType.Scalar(ScalarKind.Int64), 2));

        Assert.Equal(6 + 4 + 8, schema.MinimumSize);
        Assert.False(schema.HasVariableFields);
    }

    [Fact]
    public void MinimumSize_OfVariableFields_IsTheirPrefix()
    {
        PacketSchema schema = Create(
            new("Text", new WireType.Text(), 1),
            new("Keys", new WireType.Sequence(new WireType.Opaque(OpaqueKind.Bytes32)), 2),
            new("Maybe", s_int32, 3, IsNullable: true));

        Assert.Equal(6 + 4 + 4 + 1, schema.MinimumSize);
        Assert.True(schema.HasVariableFields);
    }

    [Fact]
    public void Validate_RejectsAMissingName()
        => Assert.Throws<InvalidOperationException>(() => new PacketSchema("", "Invalid", 1, []).Validate());

    [Fact]
    public void Validate_RejectsDuplicateOrders()
        => Assert.Throws<InvalidOperationException>(() => Create(new("A", s_int32, 1), new("B", s_int32, 1)).Validate());

    [Fact]
    public void Validate_RejectsDuplicateNames()
        => Assert.Throws<InvalidOperationException>(() => Create(new("A", s_int32, 1), new("A", s_int32, 2)).Validate());

    [Fact]
    public void Validate_AcceptsAValidSchema() => Create(new("A", s_int32, 1), new("B", s_int32, 2)).Validate();

    private static PacketSchema Create(params FieldSchema[] fields) => new("Test", "Nalix.Test", 0x1000, [FieldSchema.Header, .. fields]);
}
