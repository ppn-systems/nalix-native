// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;

namespace NxProto.Infrastructure.Generators.Python;

/// <summary>
/// Turns contract names into Python names.
/// </summary>
internal static class PythonNaming
{
    private static readonly string[] s_keywords =
    [
        "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif",
        "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "nonlocal", "not", "or",
        "pass", "raise", "return", "try", "while", "with", "yield"
    ];

    // What the body of a class uses after its members, and names its methods have.
    private static readonly HashSet<string> s_members = new(
        [
            .. s_keywords, "bool", "bytes", "classmethod", "datetime", "decode", "dict", "encode", "field", "float", "int", "list",
            "self", "str", "tuple"
        ],
        StringComparer.Ordinal);

    /// <summary>Names that the generated code uses itself.</summary>
    public static IReadOnlyList<string> Types { get; } =
    [
        .. s_keywords, "Any", "AnyPacket", "ArithmeticError", "Callable", "ClassVar", "Collection", "Context", "DateTime", "Decimal",
        "Inexact", "IntEnum", "IntFlag", "InvalidOperation", "OverflowError", "PacketHeader", "SupportsIndex", "TypeAlias", "TypeVar",
        "UUID", "Union", "ValueError", "_DECODERS", "_EXACT", "_FIRST", "_K", "_LAST_TICK", "_OpenEnum", "_Reader", "_T", "_V", "_Writer",
        "abs", "bool", "bytearray", "bytes", "classmethod", "cls", "data", "dataclass", "datetime", "decode_packet", "dict", "divmod",
        "field", "float", "int", "isinstance", "len", "list", "max", "min", "object", "packet", "property", "r", "range", "str",
        "struct", "super", "timedelta", "timezone", "tuple", "v"
    ];

    /// <summary>Returns the name of a member, which ends in an underscore where Python or the generated code takes it.</summary>
    public static string Member(string name)
    {
        string snake = CaseStyle.Snake(name);
        return s_members.Contains(snake) ? snake + "_" : snake;
    }

    /// <summary>Returns the name of a method that makes a call. A method hides what has the same name from the ones after it.</summary>
    public static string Method(string name)
    {
        string snake = CaseStyle.Snake(name);
        return s_keywords.Contains(snake) || snake is "int" or "nalix" or "p" ? snake + "_" : snake;
    }

    /// <summary>Returns the name of a value of an enumeration. Python keeps names that start with underscores to itself.</summary>
    public static string Constant(string name)
    {
        string words = name.Trim('_');
        return words.Length == 0 || char.IsDigit(words[0]) ? "_" + words
            : CaseStyle.Snake(name.TrimStart('_')).ToUpperInvariant();
    }

    /// <summary>Returns the names of all members of packets and structures.</summary>
    public static IEnumerable<string> MembersIn(IReadOnlyList<PacketSchema> packets)
        => PacketSchema.TypesIn(packets).OfType<WireType.Composite>().SelectMany(c => c.Fields)
            .Concat(packets.SelectMany(p => p.Fields))
            .Where(f => !f.IsPadding).Select(f => Member(f.Name));
}
