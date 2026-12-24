// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Infrastructure.Generators.Rust;

/// <summary>
/// Turns contract names into Rust names.
/// </summary>
internal static class RustNaming
{
    private static readonly HashSet<string> s_keywords = new(StringComparer.Ordinal)
    {
        "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "do", "dyn", "else", "enum",
        "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let", "loop", "macro", "match", "mod",
        "move", "mut", "override", "priv", "pub", "ref", "return", "static", "struct", "trait", "true", "try", "type",
        "typeof", "unsafe", "unsized", "use", "virtual", "where", "while", "yield"
    };

    /// <summary>Types that the generated code uses itself.</summary>
    public static IReadOnlyList<string> Types { get; } =
    [
        "AnyPacket", "DateTime", "DateTimeOffset", "Default", "Err", "Fn", "FnMut", "FnOnce", "From", "Guid", "GuidParseError", "Into",
        "Ok", "Option", "PacketError", "PacketHeader", "Reader", "Result", "Self", "Some", "String", "Vec", "Writer"
    ];

    /// <summary>Returns the name of a value of an enumeration.</summary>
    public static string Constant(string name) => CaseStyle.Snake(name).ToUpperInvariant();

    /// <summary>Returns the name of a struct field, escaped where Rust reserves it.</summary>
    public static string Field(string name)
    {
        string snake = CaseStyle.Snake(name);
        return snake is "self" or "super" or "crate" ? snake + "_" : s_keywords.Contains(snake) ? "r#" + snake : snake;
    }
}
