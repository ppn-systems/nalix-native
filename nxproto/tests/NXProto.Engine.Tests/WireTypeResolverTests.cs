// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Collections.Immutable;
using NXProto.Core.Models;
using NXProto.Engine.Analysis;
using Xunit;

namespace NXProto.Engine.Tests;

public sealed class WireTypeResolverTests
{
    private enum Small : byte { None }

    [Theory]
    [InlineData(typeof(bool), ScalarKind.Bool, 1)]
    [InlineData(typeof(byte), ScalarKind.UInt8, 1)]
    [InlineData(typeof(sbyte), ScalarKind.Int8, 1)]
    [InlineData(typeof(Small), ScalarKind.UInt8, 1)]
    [InlineData(typeof(char), ScalarKind.UInt16, 2)]
    [InlineData(typeof(short), ScalarKind.Int16, 2)]
    [InlineData(typeof(ushort), ScalarKind.UInt16, 2)]
    [InlineData(typeof(Half), ScalarKind.UInt16, 2)]
    [InlineData(typeof(int), ScalarKind.Int32, 4)]
    [InlineData(typeof(uint), ScalarKind.UInt32, 4)]
    [InlineData(typeof(DateOnly), ScalarKind.Int32, 4)]
    [InlineData(typeof(float), ScalarKind.Single, 4)]
    [InlineData(typeof(long), ScalarKind.Int64, 8)]
    [InlineData(typeof(ulong), ScalarKind.UInt64, 8)]
    [InlineData(typeof(double), ScalarKind.Double, 8)]
    [InlineData(typeof(DateTime), ScalarKind.Int64, 8)]
    [InlineData(typeof(TimeSpan), ScalarKind.Int64, 8)]
    [InlineData(typeof(TimeOnly), ScalarKind.Int64, 8)]
    [InlineData(typeof(Int128), ScalarKind.Int128, 16)]
    [InlineData(typeof(UInt128), ScalarKind.UInt128, 16)]
    public void Scalars_MapToTheirNumberFormat(Type type, ScalarKind kind, int size)
    {
        WireType? wireType = Resolve(type);

        Assert.Equal(new WireType.Scalar(kind), wireType);
        Assert.Equal(size, wireType!.MinimumSize);
    }

    [Theory]
    [InlineData(typeof(Guid), OpaqueKind.Guid)]
    [InlineData(typeof(decimal), OpaqueKind.Decimal)]
    [InlineData(typeof(DateTimeOffset), OpaqueKind.DateTimeOffset)]
    public void Structs_MapToSixteenOpaqueBytes(Type type, OpaqueKind kind)
    {
        Assert.Equal(new WireType.Opaque(kind), Resolve(type));
        Assert.Equal(16, Resolve(type)!.MinimumSize);
    }

    [Theory]
    [InlineData(typeof(byte[]))]
    [InlineData(typeof(List<byte>))]
    [InlineData(typeof(Memory<byte>))]
    [InlineData(typeof(ReadOnlyMemory<byte>))]
    [InlineData(typeof(Small[]))]
    public void CollectionsOfBytes_AreBinary(Type type) => Assert.Equal(new WireType.Binary(), Resolve(type));

    [Theory]
    [InlineData(typeof(int[]))]
    [InlineData(typeof(List<int>))]
    [InlineData(typeof(IReadOnlyList<int>))]
    [InlineData(typeof(HashSet<int>))]
    [InlineData(typeof(Queue<int>))]
    [InlineData(typeof(Stack<int>))]
    [InlineData(typeof(Memory<int>))]
    [InlineData(typeof(ImmutableArray<int>))]
    public void Collections_KeepTheirElementType(Type type)
        => Assert.Equal(new WireType.Sequence(new WireType.Scalar(ScalarKind.Int32)), Resolve(type));

    [Fact]
    public void Strings_AreText()
    {
        Assert.Equal(new WireType.Text(), Resolve(typeof(string)));
        Assert.Equal(new WireType.Sequence(new WireType.Text()), Resolve(typeof(string[])));
    }

    [Theory]
    [InlineData(typeof(object))]
    [InlineData(typeof(Uri))]
    [InlineData(typeof(int[][]))]
    [InlineData(typeof(int?[]))]
    [InlineData(typeof(int[,]))]
    [InlineData(typeof((int, string)))]
    [InlineData(typeof(Dictionary<int, int>))]
    public void Everything_Else_HasNoWireType(Type type) => Assert.Null(Resolve(type));

    private static WireType? Resolve(Type type) => WireTypeResolver.Resolve(ReflectionAssemblyAnalyzer.Describe(type));
}
