// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Wire;

namespace NxProto.Infrastructure.Generators.TypeScript;

/// <summary>
/// How wire types look in TypeScript, and the expressions that write and read them.
/// </summary>
internal static class TypeScriptTypeMapper
{
    /// <summary>Types that the generated code uses itself.</summary>
    public static IReadOnlyList<string> Types { get; } =
    [
        "Array", "ArrayBuffer", "BigInt", "DataView", "Map", "Math", "PacketHeader", "RangeError", "ReadonlyMap", "TextDecoder",
        "TextEncoder", "Uint8Array", "WireReader", "WireWriter"
    ];

    /// <summary>Returns the name of a property.</summary>
    public static string Property(string name)
    {
        string camel = CaseStyle.Camel(name);
        return camel is "constructor" or "declare" or "encode" ? camel + "_" : camel;
    }

    /// <summary>Returns the type of a value.</summary>
    public static string Name(WireType type) => type switch
    {
        WireType.Header => "PacketHeader",
        WireType.Scalar { Kind: ScalarKind.Bool } => "boolean",
        WireType.Scalar { Kind: ScalarKind.Int64 or ScalarKind.UInt64 } => "bigint",
        WireType.Scalar { MinimumSize: <= 8 } => "number",
        WireType.Scalar or WireType.Opaque or WireType.Binary => "Uint8Array",
        WireType.Text => "string",
        WireType.Sequence { Element: WireType.Nullable element } => $"({Name(element)})[]",
        WireType.Sequence sequence => $"{Name(sequence.Element)}[]",
        WireType.Map map => $"Map<{Name(map.Key)}, {Name(map.Value)}>",
        WireType.Nullable nullable => $"{Name(nullable.Value)} | null",
        WireType.Composite composite => composite.Name,
        _ => throw Unsupported(type)
    };

    /// <summary>Returns the value a property starts with.</summary>
    public static string Default(WireType type) => type switch
    {
        WireType.Header => "new PacketHeader()",
        WireType.Text => "\"\"",
        WireType.Binary => "new Uint8Array(0)",
        WireType.Sequence => "[]",
        WireType.Map => "new Map()",
        WireType.Nullable => "null",
        WireType.Composite composite => Literal(composite, Default),
        _ => Name(type) switch
        {
            "boolean" => "false",
            "bigint" => "0n",
            "number" => "0",
            _ => $"new Uint8Array({type.MinimumSize})"
        }
    };

    /// <summary>Returns an expression that writes <paramref name="value"/> to the writer <c>w</c>.</summary>
    public static string Write(WireType type, string value) => type switch
    {
        WireType.Header => $"w.header({value})",
        WireType.Scalar { MinimumSize: <= 8 } scalar => $"w.{Accessor(scalar.Kind)}({value})",
        WireType.Scalar or WireType.Opaque => $"w.fixed({value}, {type.MinimumSize})",
        WireType.Text => $"w.text({value})",
        WireType.Binary => $"w.binary({value})",
        WireType.Sequence sequence => $"w.sequence({value}, (item) => {Write(sequence.Element, "item")})",
        WireType.Map map => $"w.map({value}, (key) => {Write(map.Key, "key")}, (value) => {Write(map.Value, "value")})",
        WireType.Nullable nullable => $"w.optional({value}, (value) => {Write(nullable.Value, "value")})",
        WireType.Composite composite => $"write{composite.Name}(w, {value})",
        _ => throw Unsupported(type)
    };

    /// <summary>Returns an expression that reads a value from the reader <c>r</c>.</summary>
    public static string Read(WireType type) => type switch
    {
        WireType.Header => "r.header()",
        WireType.Scalar { MinimumSize: <= 8 } scalar => $"r.{Accessor(scalar.Kind)}()",
        WireType.Scalar or WireType.Opaque => $"r.fixed({type.MinimumSize})",
        WireType.Text => "r.text()",
        WireType.Binary => "r.binary()",
        WireType.Sequence sequence => $"r.sequence({sequence.Element.MinimumSize}, () => {Read(sequence.Element)})",
        WireType.Map map => $"r.map({map.EntrySize}, () => {Read(map.Key)}, () => {Read(map.Value)})",
        WireType.Nullable nullable => $"r.optional(() => {Read(nullable.Value)})",
        WireType.Composite composite => $"read{composite.Name}(r)",
        _ => throw Unsupported(type)
    };

    /// <summary>Returns an object literal with a value for each field of a structure.</summary>
    public static string Literal(WireType.Composite composite, Func<WireType, string> value) => "{ " + string.Join(", ",
        composite.Fields.Where(f => !f.IsPadding).Select(f => $"{Property(f.Name)}: {value(f.Type)}")) + " }";

    private static string Accessor(ScalarKind kind) => kind switch
    {
        ScalarKind.Single => "float32",
        ScalarKind.Double => "float64",
        _ => kind.ToString().ToLowerInvariant()
    };

    private static NotSupportedException Unsupported(WireType type) => new($"TypeScript has no mapping for '{type}'.");
}
