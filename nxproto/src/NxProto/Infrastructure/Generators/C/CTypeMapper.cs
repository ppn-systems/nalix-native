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
    /// <summary>Types a sequence may hold, with the name of the sequence and its stem.</summary>
    public static IReadOnlyList<(string Element, string Array, string ArrayId)> Arrays { get; } =
    [
        ("uint8_t", "ByteArray", "byte_array"),
        ("int8_t", "Int8Array", "int8_array"),
        ("int16_t", "Int16Array", "int16_array"),
        ("uint16_t", "UInt16Array", "uint16_array"),
        ("int32_t", "Int32Array", "int32_array"),
        ("uint32_t", "UInt32Array", "uint32_array"),
        ("int64_t", "Int64Array", "int64_array"),
        ("uint64_t", "UInt64Array", "uint64_array"),
        ("float", "FloatArray", "float_array"),
        ("double", "DoubleArray", "double_array"),
        ("Int128", "Int128Array", "int128_array"),
        ("UInt128", "UInt128Array", "uint128_array"),
        ("Bytes16", "Bytes16Array", "bytes16_array"),
        ("Bytes32", "Bytes32Array", "bytes32_array"),
        ("Bytes64", "Bytes64Array", "bytes64_array"),
        ("Guid", "GuidArray", "guid_array"),
        ("Decimal", "DecimalArray", "decimal_array"),
        ("DateTimeOffset", "DateTimeOffsetArray", "date_time_offset_array"),
        ("Text", "TextArray", "text_array")
    ];

    /// <summary>Returns the C type for a wire type.</summary>
    public static CTypeMapper Of(WireType type) => type switch
    {
        WireType.Header => new("PacketHeader", "header"),
        WireType.Text => new("Text", "text"),
        WireType.Binary => new("ByteArray", "byte_array"),
        WireType.Scalar scalar => OfScalar(scalar.Kind),
        WireType.Opaque { Kind: OpaqueKind.DateTimeOffset } => new("DateTimeOffset", "date_time_offset"),
        WireType.Opaque opaque => new(opaque.Kind.ToString(), CaseStyle.Snake(opaque.Kind.ToString())),
        WireType.Sequence sequence => OfSequence(Of(sequence.Element)),
        _ => throw new NotSupportedException($"C has no mapping for '{type}'.")
    };

    /// <summary>Returns the names of the C types that the fields of some packets need, those of elements included.</summary>
    public static HashSet<string> NamesIn(IEnumerable<PacketField> fields)
    {
        HashSet<string> names = new(StringComparer.Ordinal);
        foreach (PacketField field in fields)
        {
            _ = names.Add(Of(field.Type).Name);
            if (field.Type is WireType.Sequence { Element: var element })
            {
                _ = names.Add(Of(element).Name);
            }
        }
        return names;
    }

    /// <summary>Whether values own heap memory after they were read.</summary>
    public static bool OwnsMemory(WireType type) => type is WireType.Prefixed;

    /// <summary>Name of the function that releases a value that owns memory.</summary>
    public static string FreeFunction(WireType type)
        => type is WireType.Text ? "text_free" : $"{Arrays.First(a => a.Array == Of(type).Name).ArrayId}_free";

    private static CTypeMapper OfScalar(ScalarKind kind) => kind switch
    {
        ScalarKind.Bool => new("uint8_t", "bool"), // kept as a byte: bool may be larger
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

    private static CTypeMapper OfSequence(CTypeMapper element)
        => new(Arrays.First(a => a.Element == element.Name).Array, element.Id + "_array");
}
