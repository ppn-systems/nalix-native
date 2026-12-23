// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Wire;

namespace NxProto.Infrastructure.Generators.Rust;

/// <summary>
/// How wire types look in Rust, and the expressions that write and read them.
/// </summary>
internal static class RustTypeMapper
{
    /// <summary>Returns the type of a value.</summary>
    public static string Name(WireType type) => type switch
    {
        WireType.Header => "PacketHeader",
        WireType.Scalar scalar => ScalarName(scalar.Kind),
        WireType.Enumeration enumeration => enumeration.Name,
        WireType.Opaque { Kind: OpaqueKind.Guid or OpaqueKind.DateTime or OpaqueKind.DateTimeOffset } opaque => opaque.Kind.ToString(),
        WireType.Opaque opaque => $"[u8; {opaque.MinimumSize}]",
        WireType.Text => "String",
        WireType.Binary => "Vec<u8>",
        WireType.Sequence sequence => $"Vec<{Name(sequence.Element)}>",
        WireType.Map map => $"Vec<({Name(map.Key)}, {Name(map.Value)})>",
        WireType.Nullable nullable => $"Option<{Name(nullable.Value)}>",
        WireType.Composite composite => composite.Name,
        _ => throw Unsupported(type)
    };

    /// <summary>Returns an expression that writes the value in <paramref name="place"/> to the writer <c>w</c>.</summary>
    public static string Write(WireType type, string place) => Write(type, place, "&" + place);

    /// <summary>Returns an expression that writes the value behind <paramref name="reference"/> to the writer <c>w</c>.</summary>
    public static string WriteReferenced(WireType type, string reference) => Write(type, "*" + reference, reference);

    /// <summary>Returns an expression that reads a value from the reader <c>r</c>, or returns the error.</summary>
    public static string Read(WireType type) => type switch
    {
        WireType.Header => "PacketHeader::from_bytes(r.take()?)",
        WireType.Scalar { Kind: ScalarKind.Bool } => "r.take::<1>()? != [0]",
        WireType.Scalar scalar => $"{ScalarName(scalar.Kind)}::from_le_bytes(r.take()?)",
        WireType.Enumeration enumeration => $"{enumeration.Name}({Read(enumeration.Number)})",
        WireType.Opaque { Kind: OpaqueKind.Guid or OpaqueKind.DateTime or OpaqueKind.DateTimeOffset } opaque =>
            $"{opaque.Kind}::from_wire(r.take()?)",
        _ => ReadResult(type) + "?"
    };

    // The same as a Result, for closures.
    private static string ReadResult(WireType type) => type switch
    {
        WireType.Opaque { Kind: OpaqueKind.Bytes32 or OpaqueKind.Decimal } => "r.take()",
        WireType.Text => "r.text()",
        WireType.Binary => "r.bytes()",
        WireType.Sequence sequence => $"r.sequence({sequence.Element.MinimumSize}, |r| {ReadResult(sequence.Element)})",
        WireType.Map map => $"r.sequence({map.EntrySize}, |r| Ok(({Read(map.Key)}, {Read(map.Value)})))",
        WireType.Nullable nullable => $"r.optional(|r| {ReadResult(nullable.Value)})",
        WireType.Composite composite => $"{composite.Name}::read(r)",
        _ => $"Ok({Read(type)})"
    };

    private static string Write(WireType type, string value, string reference) => type switch
    {
        WireType.Header => $"w.put(&{Receiver(reference)}.to_bytes())",
        WireType.Scalar { Kind: ScalarKind.Bool } => $"w.put(&[{value} as u8])",
        WireType.Scalar => $"w.put(&{Receiver(reference)}.to_le_bytes())",
        WireType.Enumeration => $"w.put(&{Receiver(reference)}.0.to_le_bytes())",
        WireType.Opaque { Kind: OpaqueKind.Guid or OpaqueKind.DateTime or OpaqueKind.DateTimeOffset } =>
            $"w.put(&{Receiver(reference)}.to_wire())",
        WireType.Opaque => $"w.put({reference})",
        WireType.Text => $"w.bytes({Receiver(reference)}.as_bytes())",
        WireType.Binary => $"w.bytes({reference})",
        WireType.Sequence sequence => $"w.sequence({reference}, |w, item| {WriteReferenced(sequence.Element, "item")})",
        WireType.Map map => $"w.sequence({reference}, |w, (key, value)| {{ {WriteReferenced(map.Key, "key")}?; {WriteReferenced(map.Value, "value")} }})",
        WireType.Nullable nullable => $"w.optional({reference}, |w, value| {WriteReferenced(nullable.Value, "value")})",
        WireType.Composite => $"{Receiver(reference)}.write(w)",
        _ => throw Unsupported(type)
    };

    // Method calls borrow and dereference on their own.
    private static string Receiver(string reference) => reference.TrimStart('&');

    private static string ScalarName(ScalarKind kind) => kind switch
    {
        ScalarKind.Bool => "bool",
        ScalarKind.UInt8 => "u8",
        ScalarKind.Int8 => "i8",
        ScalarKind.UInt16 => "u16",
        ScalarKind.Int16 => "i16",
        ScalarKind.UInt32 => "u32",
        ScalarKind.Int32 => "i32",
        ScalarKind.UInt64 => "u64",
        ScalarKind.Int64 => "i64",
        ScalarKind.UInt128 => "u128",
        ScalarKind.Int128 => "i128",
        ScalarKind.Single => "f32",
        ScalarKind.Double => "f64",
        _ => throw new NotSupportedException($"Rust has no mapping for '{kind}'.")
    };

    private static NotSupportedException Unsupported(WireType type) => new($"Rust has no mapping for '{type}'.");
}
