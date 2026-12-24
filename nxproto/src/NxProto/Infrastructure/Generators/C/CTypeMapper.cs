// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;

namespace NxProto.Infrastructure.Generators.C;

/// <summary>
/// How a wire type looks in C.
/// </summary>
/// <param name="Name">Name of the type.</param>
/// <param name="Id">Stem of the functions that handle it.</param>
internal sealed record CTypeMapper(string Name, string Id)
{
    /// <summary>Returns the C type for a wire type.</summary>
    public static CTypeMapper Of(WireType type) => type switch
    {
        WireType.Header => new("PacketHeader", "header"),
        WireType.Text => new("Text", "text"),
        WireType.Binary => new("ByteArray", "byte_array"),
        WireType.Scalar scalar => OfScalar(scalar.Kind),
        WireType.Opaque opaque => new(opaque.Kind.ToString(), CaseStyle.Snake(opaque.Kind.ToString())),
        WireType.Composite composite => new(composite.Name, "struct_" + CNaming.Function(composite.Name)),
        WireType.Enumeration enumeration => new(enumeration.Name, "enum_" + CNaming.Function(enumeration.Name)),
        WireType.Sequence sequence => new(Stem(sequence.Element) + "Array", Of(sequence.Element).Id + "_array"),
        WireType.Map map => new($"{Stem(map.Key)}{Stem(map.Value)}Map", $"{Of(map.Key).Id}_{Of(map.Value).Id}_map"),
        WireType.Nullable nullable => new("Optional" + Stem(nullable.Value), "optional_" + Of(nullable.Value).Id),
        _ => throw new NotSupportedException($"C has no mapping for '{type}'.")
    };

    /// <summary>Returns the name of the struct that holds one pair of a map.</summary>
    public static string EntryName(WireType.Map map) => Of(map).Name[..^"Map".Length] + "Entry";

    /// <summary>Whether <c>DateTime</c> is needed: packets use it or a type that is made of it.</summary>
    public static bool UsesDateTime(IEnumerable<WireType> types)
        => types.Any(t => t is WireType.Opaque { Kind: OpaqueKind.DateTime or OpaqueKind.DateTimeOffset });

    /// <summary>Whether values own heap memory after they were read.</summary>
    public static bool OwnsMemory(WireType type) => type is WireType.Prefixed || type.Parts.Any(OwnsMemory);

    /// <summary>Whether a packet owns heap memory after it was read, and so has a function that releases it.</summary>
    public static bool OwnsMemory(PacketSchema packet) => packet.Fields.Any(f => OwnsMemory(f.Type));

    /// <summary>
    /// Name of the function that releases a value that owns memory. Types that share a C type share the function.
    /// </summary>
    public static string FreeFunction(WireType type) => type is WireType.Composite
        ? CNaming.Function(Of(type).Name) + "_free"
        : CaseStyle.Snake(Of(type).Name).Replace("u_int", "uint", StringComparison.Ordinal) + "_free";

    // A bool is kept as a byte: its size depends on the compiler.
    private static CTypeMapper OfScalar(ScalarKind kind) => kind switch
    {
        ScalarKind.Bool => new("uint8_t", "bool"),
        ScalarKind.UInt8 => new("uint8_t", "uint8"),
        ScalarKind.Int8 => new("int8_t", "int8"),
        ScalarKind.UInt16 => new("uint16_t", "uint16"),
        ScalarKind.Int16 => new("int16_t", "int16"),
        ScalarKind.UInt32 => new("uint32_t", "uint32"),
        ScalarKind.Int32 => new("int32_t", "int32"),
        ScalarKind.UInt64 => new("uint64_t", "uint64"),
        ScalarKind.Int64 => new("int64_t", "int64"),
        ScalarKind.UInt128 => new("UInt128", "uint128"),
        ScalarKind.Int128 => new("Int128", "int128"),
        ScalarKind.Single => new("float", "float"),
        ScalarKind.Double => new("double", "double"),
        _ => throw new NotSupportedException($"C has no mapping for '{kind}'.")
    };

    // What a type is called inside the names of other types.
    private static string Stem(WireType type) => type switch
    {
        WireType.Scalar { Kind: ScalarKind.Bool or ScalarKind.UInt8 } => "Byte",
        WireType.Scalar { Kind: ScalarKind.Single } => "Float",
        WireType.Scalar scalar => scalar.Kind.ToString(),
        _ => Of(type).Name
    };
}
