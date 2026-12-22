// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;
using Xunit;

namespace NxProto.Tests.Domain;

public sealed class WireFieldTests
{
    [Fact]
    public void Fields_WithTheSameContent_AreEqual()
    {
        static WireField Field(string name) => new(name, new WireType.Sequence(new WireType.Text()));

        Assert.Equal(Field("Tags"), Field("Tags"));
        Assert.NotEqual(Field("Tags"), Field("Names"));
    }

    [Fact]
    public void Header_TakesSixBytes()
    {
        Assert.True(WireField.Header.IsHeader);
        Assert.False(WireField.Header.Type.IsVariable);
        Assert.Equal(6, WireField.Header.Type.MinimumSize);
    }
}
