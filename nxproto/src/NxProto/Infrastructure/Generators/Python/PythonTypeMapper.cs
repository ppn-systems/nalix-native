// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Wire;

namespace NxProto.Infrastructure.Generators.Python;

/// <summary>
/// How wire types look in Python, and the expressions that write and read them.
/// </summary>
internal static class PythonTypeMapper
{
    /// <summary>Returns the type of a value.</summary>
    public static string Name(WireType type) => type switch
    {
        WireType.Header => "PacketHeader",
        WireType.Scalar { Kind: ScalarKind.Bool } => "bool",
        WireType.Scalar { Kind: ScalarKind.Single or ScalarKind.Double } => "float",
        WireType.Scalar => "int",
        WireType.Enumeration enumeration => enumeration.Name,
        WireType.Opaque { Kind: OpaqueKind.Guid } => "UUID",
        WireType.Opaque { Kind: OpaqueKind.Decimal } => "Decimal",
        WireType.Opaque { Kind: OpaqueKind.DateTime or OpaqueKind.DateTimeOffset } => "datetime",
        WireType.Opaque or WireType.Binary => "bytes",
        WireType.Text => "str",
        WireType.Sequence sequence => $"list[{Name(sequence.Element)}]",
        WireType.Map map when IsHashable(map.Key) => $"dict[{Name(map.Key)}, {Name(map.Value)}]",
        WireType.Map map => $"list[tuple[{Name(map.Key)}, {Name(map.Value)}]]",
        WireType.Nullable nullable => $"{Name(nullable.Value)} | None",
        WireType.Composite composite => composite.Name,
        _ => throw Unsupported(type)
    };

    /// <summary>Returns the value a member starts with. Every object gets one of its own where it can be changed.</summary>
    public static string Default(WireType type) => type switch
    {
        WireType.Header or WireType.Composite => $"field(default_factory={Name(type)})",
        WireType.Scalar { Kind: ScalarKind.Bool } => "False",
        WireType.Scalar { Kind: ScalarKind.Single or ScalarKind.Double } => "0.0",
        WireType.Scalar => "0",
        WireType.Enumeration enumeration => enumeration.Values.FirstOrDefault(v => v.Value == 0) is { } zero
            ? $"{enumeration.Name}.{PythonNaming.Constant(zero.Name)}"
            : $"{enumeration.Name}(0)",
        WireType.Opaque { Kind: OpaqueKind.Guid } => "UUID(int=0)",
        WireType.Opaque { Kind: OpaqueKind.Decimal } => "Decimal(0)",
        WireType.Opaque { Kind: OpaqueKind.DateTime } => "DateTime.from_ticks(0, 0)",
        WireType.Opaque { Kind: OpaqueKind.DateTimeOffset } => "DateTime.from_ticks(0)",
        WireType.Opaque => $"bytes({type.MinimumSize})",
        WireType.Binary => "b\"\"",
        WireType.Text => "\"\"",
        WireType.Map map when IsHashable(map.Key) => "field(default_factory=dict)",
        WireType.Sequence or WireType.Map => "field(default_factory=list)",
        WireType.Nullable => "None",
        _ => throw Unsupported(type)
    };

    /// <summary>Returns an expression that writes <paramref name="value"/> to the writer <c>w</c>.</summary>
    public static string Write(WireType type, string value) => type switch
    {
        WireType.Header => $"w.header({value})",
        WireType.Scalar scalar => $"w.{Accessor(scalar.Kind)}({value})",
        WireType.Enumeration { IsFlags: true } => $"w.flags({value}, {type.MinimumSize})",
        WireType.Enumeration enumeration => Write(enumeration.Number, value),
        WireType.Opaque { Kind: OpaqueKind.Guid } => $"w.fixed({value}.bytes_le, 16)",
        WireType.Opaque { Kind: OpaqueKind.Decimal } => $"_write_decimal(w, {value})",
        WireType.Opaque { Kind: OpaqueKind.DateTime } => $"_write_date_time(w, {value})",
        WireType.Opaque { Kind: OpaqueKind.DateTimeOffset } => $"_write_date_time_offset(w, {value})",
        WireType.Opaque => $"w.fixed({value}, {type.MinimumSize})",
        WireType.Text => $"w.text({value})",
        WireType.Binary => $"w.binary({value})",
        WireType.Sequence { Element: WireType.Scalar element } when Layout(element) is { } layout => $"w.numbers({value}, \"{layout}\")",
        WireType.Sequence sequence => $"w.sequence({value}, {Writer(sequence.Element)})",
        WireType.Map map => $"w.pairs({value}{(IsHashable(map.Key) ? ".items()" : "")}, {Writer(map.Key)}, {Writer(map.Value)})",
        WireType.Nullable nullable => $"w.optional({value}, {Writer(nullable.Value)})",
        WireType.Composite => $"{value}._write(w)",
        _ => throw Unsupported(type)
    };

    /// <summary>Returns an expression that reads a value from the reader <c>r</c>.</summary>
    public static string Read(WireType type) => type switch
    {
        WireType.Header => "r.header()",
        WireType.Scalar scalar => $"r.{Accessor(scalar.Kind)}()",
        WireType.Enumeration { IsFlags: true } flags => $"{flags.Name}(r.flags({flags.MinimumSize}))",
        WireType.Enumeration enumeration => $"{enumeration.Name}({Read(enumeration.Number)})",
        WireType.Opaque { Kind: OpaqueKind.Guid } => "UUID(bytes_le=r.fixed(16))",
        WireType.Opaque { Kind: OpaqueKind.Decimal } => "_read_decimal(r)",
        WireType.Opaque { Kind: OpaqueKind.DateTime } => "_read_date_time(r)",
        WireType.Opaque { Kind: OpaqueKind.DateTimeOffset } => "_read_date_time_offset(r)",
        WireType.Opaque => $"r.fixed({type.MinimumSize})",
        WireType.Text => "r.text()",
        WireType.Binary => "r.binary()",
        WireType.Sequence { Element: WireType.Scalar element } when Layout(element) is { } layout => $"r.numbers(\"{layout}\")",
        WireType.Sequence sequence => $"r.sequence({sequence.Element.MinimumSize}, {Reader(sequence.Element)})",
        WireType.Map map when IsHashable(map.Key) => $"dict({ReadPairs(map)})",
        WireType.Map map => ReadPairs(map),
        WireType.Nullable nullable => $"r.optional({Reader(nullable.Value)})",
        WireType.Composite composite => $"{composite.Name}._read(r)",
        _ => throw Unsupported(type)
    };

    /// <summary>Returns how the module <c>struct</c> names a type, or null when it does not know it.</summary>
    public static string? Layout(WireType type) => type switch
    {
        WireType.Padding padding => $"{padding.Size}x",
        WireType.Enumeration { IsFlags: false } enumeration => Layout(enumeration.Number),
        WireType.Scalar scalar => scalar.Kind switch
        {
            ScalarKind.Bool => "?",
            ScalarKind.UInt8 => "B",
            ScalarKind.Int8 => "b",
            ScalarKind.UInt16 => "H",
            ScalarKind.Int16 => "h",
            ScalarKind.UInt32 => "I",
            ScalarKind.Int32 => "i",
            ScalarKind.UInt64 => "Q",
            ScalarKind.Int64 => "q",
            ScalarKind.Single => "f",
            ScalarKind.Double => "d",
            _ => null
        },
        _ => null
    };

    /// <summary>Returns an expression that makes a value of <paramref name="value"/>, which <c>struct</c> read.</summary>
    public static string FromLayout(WireType type, string value) => type is WireType.Enumeration enumeration ? $"{enumeration.Name}({value})" : value;

    /// <summary>
    /// Whether a value can be the key of a <c>dict</c>. Structures can when all of their members can: they are frozen where
    /// they are part of a key.
    /// </summary>
    public static bool IsHashable(WireType type)
        => type is not (WireType.Header or WireType.Sequence or WireType.Map) && type.Parts.All(IsHashable);

    /// <summary>
    /// Returns a number of an enumeration as Python has it. Flags are bits without a sign, as Python makes negative flags
    /// positive on its own, but not in every version.
    /// </summary>
    public static Int128 Number(WireType.Enumeration enumeration, Int128 value)
        => enumeration.IsFlags ? value & ((Int128.One << (8 * enumeration.MinimumSize)) - 1) : value;

    private static string ReadPairs(WireType.Map map) => $"r.pairs({map.EntrySize}, {Reader(map.Key)}, {Reader(map.Value)})";

    // Functions for the items of a collection: a method as it is, anything else as a lambda.
    private static string Writer(WireType type)
    {
        string call = Write(type, "item");
        return call.StartsWith("w.", StringComparison.Ordinal) && call.EndsWith("(item)", StringComparison.Ordinal)
            ? call[..^"(item)".Length]
            : $"lambda item: {call}";
    }

    private static string Reader(WireType type)
    {
        string call = Read(type);
        return call.StartsWith("r.", StringComparison.Ordinal) && call.EndsWith("()", StringComparison.Ordinal)
            ? call[..^"()".Length]
            : $"lambda: {call}";
    }

    private static string Accessor(ScalarKind kind) => kind switch
    {
        ScalarKind.Bool => "boolean",
        ScalarKind.Single => "float32",
        ScalarKind.Double => "float64",
        _ => kind.ToString().ToLowerInvariant()
    };

    private static NotSupportedException Unsupported(WireType type) => new($"Python has no mapping for '{type}'.");
}
