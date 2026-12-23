// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Wire;
using NxProto.Domain.Contracts;
using NxProto.Tests.Infrastructure;
using Xunit;

namespace NxProto.Tests.Domain;

public sealed class WireTypeMapperTests
{
    [Theory]
    [InlineData("bool", ScalarKind.Bool, 1)]
    [InlineData("byte", ScalarKind.UInt8, 1)]
    [InlineData("sbyte", ScalarKind.Int8, 1)]
    [InlineData("Unnamed", ScalarKind.UInt8, 1)]
    [InlineData("char", ScalarKind.UInt16, 2)]
    [InlineData("short", ScalarKind.Int16, 2)]
    [InlineData("ushort", ScalarKind.UInt16, 2)]
    [InlineData("Half", ScalarKind.UInt16, 2)]
    [InlineData("int", ScalarKind.Int32, 4)]
    [InlineData("uint", ScalarKind.UInt32, 4)]
    [InlineData("DateOnly", ScalarKind.Int32, 4)]
    [InlineData("float", ScalarKind.Single, 4)]
    [InlineData("long", ScalarKind.Int64, 8)]
    [InlineData("ulong", ScalarKind.UInt64, 8)]
    [InlineData("double", ScalarKind.Double, 8)]
    [InlineData("TimeSpan", ScalarKind.Int64, 8)]
    [InlineData("TimeOnly", ScalarKind.Int64, 8)]
    [InlineData("Int128", ScalarKind.Int128, 16)]
    [InlineData("UInt128", ScalarKind.UInt128, 16)]
    public void Scalars_MapToTheirNumberFormat(string type, ScalarKind kind, int size)
    {
        WireType? wireType = Map(type);

        Assert.Equal(new WireType.Scalar(kind), wireType);
        Assert.Equal(size, wireType!.MinimumSize);
    }

    [Theory]
    [InlineData("Guid", OpaqueKind.Guid)]
    [InlineData("decimal", OpaqueKind.Decimal)]
    [InlineData("DateTimeOffset", OpaqueKind.DateTimeOffset)]
    public void Structs_MapToSixteenOpaqueBytes(string type, OpaqueKind kind)
    {
        Assert.Equal(new WireType.Opaque(kind), Map(type));
        Assert.Equal(16, Map(type)!.MinimumSize);
    }

    [Fact]
    public void ADateTime_IsNoPlainNumber()
    {
        Assert.Equal(new WireType.Opaque(OpaqueKind.DateTime), Map("DateTime"));
        Assert.Equal(8, Map("DateTime")!.MinimumSize);
    }

    [Fact]
    public void Enums_KeepTheirNamesAndNumbers()
    {
        ContractMember member = Source.Member("Color[]", "[Flags] public enum Color : ushort { None, Red = 1 << 3, All = 0xFFFF }");

        WireType.Enumeration color = Assert.IsType<WireType.Enumeration>(Assert.IsType<WireType.Sequence>(WireTypeMapper.Map(member)).Element);
        Assert.Equal("Color", color.Name);
        Assert.Equal(ScalarKind.UInt16, color.Number.Kind);
        Assert.True(color.IsFlags);
        Assert.Equal([new("None", 0), new("Red", 8), new("All", 0xFFFF)], color.Values);
    }

    [Theory]
    [InlineData("byte[]")]
    [InlineData("List<byte>")]
    [InlineData("Memory<byte>")]
    [InlineData("ReadOnlyMemory<byte>")]
    [InlineData("Unnamed[]")]
    public void CollectionsOfBytes_AreBinary(string type) => Assert.Equal(new WireType.Binary(), Map(type));

    [Theory]
    [InlineData("int[]")]
    [InlineData("List<int>")]
    [InlineData("IReadOnlyList<int>")]
    [InlineData("HashSet<int>")]
    [InlineData("Queue<int>")]
    [InlineData("Stack<int>")]
    [InlineData("Memory<int>")]
    [InlineData("System.Collections.Immutable.ImmutableArray<int>")]
    public void Collections_KeepTheirElementType(string type)
        => Assert.Equal(new WireType.Sequence(new WireType.Scalar(ScalarKind.Int32)), Map(type));

    [Fact]
    public void Strings_AreText()
    {
        Assert.Equal(new WireType.Text(), Map("string"));
        Assert.Equal(new WireType.Sequence(new WireType.Text()), Map("string[]"));
    }

    [Theory]
    [InlineData("int?", "int32?")]
    [InlineData("int?[]", "int32?[]")]
    [InlineData("int[][]", "int32[][]")]
    [InlineData("List<byte[]>", "bytes[]")]
    [InlineData("Dictionary<string, List<long?>>", "{text:int64?[]}")]
    [InlineData("(int, string)", "Int32StringTuple(int32,text)")]
    [InlineData("(int, bool)[]", "Int32BooleanTuple(int32,bool)[]")]
    [InlineData("(int, bool)?", "Int32BooleanTuple(int32,bool)?")]
    [InlineData("(string, (byte, int))", "StringByteInt32TupleTuple(text,ByteInt32Tuple(uint8,int32))")]
    public void TypesInsideOthers_AreWrittenOneAfterTheOther(string type, string expected) => Assert.Equal(expected, Describe(Map(type)!));

    // Offsets as the .NET runtime has them.
    [Theory]
    [InlineData("(int, bool)", "Int32BooleanMemoryTuple(int32,bool,_3)")]
    [InlineData("(int, int)", "Int32Int32Tuple(int32,int32)")]
    [InlineData("(byte, short)", "ByteInt16MemoryTuple(int16,uint8,_1)")]
    [InlineData("(byte, long, bool, short, int)", "ByteInt64BooleanInt16Int32MemoryTuple(int64,int32,int16,uint8,bool)")]
    [InlineData("(float, Guid)", "SingleGuidMemoryTuple(single,Guid,_4)")]
    [InlineData("(byte, Int128)", "ByteInt128MemoryTuple(uint8,_15,int128)")]
    [InlineData("(TimeSpan, byte, bool)", "TimeSpanByteBooleanMemoryTuple(uint8,bool,_6,int64)")]
    [InlineData("((byte, int), long)", "ByteInt32TupleInt64MemoryTuple(int64,ByteInt32MemoryTuple(int32,uint8,_3))")]
    [InlineData("(Half, Half, Half)", "HalfHalfHalfMemoryTuple(uint16,uint16,uint16,_2)")]
    public void TuplesOfPlainValues_AreCopiedFromMemory(string type, string expected) => Assert.Equal(expected, Describe(Map(type)!));

    [Theory]
    [InlineData("public struct S { public byte A; public int B; public short C; }", "S(uint8,_3,int32,int16,_2)")]
    [InlineData("public struct S { private long _a; public bool B { get; set; } }", "S(int64,bool,_7)")]
    [InlineData("[StructLayout(LayoutKind.Sequential, Pack = 1)] public struct S { public byte A; public int B; }", "S(uint8,int32)")]
    [InlineData("[StructLayout(LayoutKind.Sequential, Pack = 2)] public struct S { public byte A; public int B; public byte C; }", "S(uint8,_1,int32,uint8,_1)")]
    [InlineData("public struct S { public byte A; public T B; } public struct T { public byte C; public Guid D; }", "S(uint8,_3,T(uint8,_3,Guid))")]
    public void Structs_AreCopiedFromMemory(string declaration, string expected)
    {
        ContractMember member = Source.Member("S", declaration);

        Assert.Equal(expected, Describe(WireTypeMapper.Map(member)!));
    }

    [Fact]
    public void TypesWithAFormatter_AreWrittenMemberByMember()
    {
        ContractMember member = Source.Member("Page<Item>[]", """
            [GenerateFormatter] public class Item { [SerializeOrder(1)] public byte B; [SerializeOrder(0)] public int A; }
            [GenerateFormatter] public class Page<T> { public T First; public T[] Rest; }
            """);

        Assert.Equal("PageOfItem(Item(int32,uint8),Item(int32,uint8)[])[]", Describe(WireTypeMapper.Map(member)!));
    }

    // The member is a T there, so Nalix does not know that it could copy the tuple.
    [Fact]
    public void TuplesInGenericClasses_AreWrittenItemByItem() => Assert.Equal(
        "PageOfInt32BooleanTuple(Int32BooleanTuple(int32,bool),Int32BooleanMemoryTuple(int32,bool,_3))",
        Describe(WireTypeMapper.Map(Source.Member("Page<(int, bool)>", "[GenerateFormatter] public class Page<T> { public T First; public (int, bool) Second; }"))!));

    [Theory]
    [InlineData("object")]
    [InlineData("Uri")]
    [InlineData("int[,]")]
    [InlineData("SortedDictionary<int, int>")]
    [InlineData("(int, decimal)")]
    [InlineData("(int, DateTimeOffset)")]
    [InlineData("(int, int?)")]
    [InlineData("(int, int, int, int, int, string)")]
    [InlineData("(int, int, int, int, int, int, int, int)")]
    [InlineData("Index")]
    [InlineData("Unknown")]
    [InlineData("Endless")]
    [InlineData("Empty")]
    [InlineData("Union")]
    [InlineData("Sized")]
    public void Everything_Else_HasNoWireType(string type) => Assert.Null(WireTypeMapper.Map(Source.Member(type, """
        public class Unknown { public int A; }
        [GenerateFormatter] public class Endless { public Endless Next; }
        [GenerateFormatter] public class Empty;
        [StructLayout(LayoutKind.Explicit)] public struct Union { [FieldOffset(0)] public int A; [FieldOffset(0)] public float B; }
        [StructLayout(LayoutKind.Sequential, Size = 64)] public struct Sized { public int A; }
        """)));

    private static WireType? Map(string type) => WireTypeMapper.Map(Source.Member(type, "public enum Small : byte { None } public enum Unnamed : byte;"));

    private static string Describe(WireType type) => type switch
    {
        WireType.Scalar scalar => scalar.Kind.ToString().ToLowerInvariant(),
        WireType.Enumeration enumeration => enumeration.Name,
        WireType.Opaque opaque => opaque.Kind.ToString(),
        WireType.Text => "text",
        WireType.Binary => "bytes",
        WireType.Padding padding => $"_{padding.Size}",
        WireType.Nullable nullable => Describe(nullable.Value) + "?",
        WireType.Sequence sequence => Describe(sequence.Element) + "[]",
        WireType.Map map => $"{{{Describe(map.Key)}:{Describe(map.Value)}}}",
        WireType.Composite composite => $"{composite.Name}({string.Join(",", composite.Fields.Select(f => Describe(f.Type)))})",
        _ => throw new NotSupportedException(type.ToString())
    };
}
