// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NXProto.Core.Models;
using Xunit;

namespace NXProto.Core.Tests;

public sealed class FieldSchemaTests
{
    [Fact]
    public void Fields_WithTheSameContent_AreEqual()
    {
        static FieldSchema Field(int order) => new("Tags", new WireType.Sequence(new WireType.Text()), order);

        Assert.Equal(Field(1), Field(1));
        Assert.NotEqual(Field(1), Field(2));
    }

    [Fact]
    public void Header_TakesSixBytes()
    {
        Assert.True(FieldSchema.Header.IsHeader);
        Assert.False(FieldSchema.Header.IsVariable);
        Assert.Equal(6, FieldSchema.Header.MinimumSize);
    }
}
