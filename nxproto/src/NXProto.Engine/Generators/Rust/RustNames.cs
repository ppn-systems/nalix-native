// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Text;

namespace NXProto.Engine.Generators.Rust;

/// <summary>
/// Turns contract names into Rust names.
/// </summary>
internal static class RustNames
{
    private static readonly HashSet<string> s_keywords = new(StringComparer.Ordinal)
    {
        "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "do", "dyn", "else", "enum",
        "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let", "loop", "macro", "match", "mod",
        "move", "mut", "override", "priv", "pub", "ref", "return", "static", "struct", "trait", "true", "try", "type",
        "typeof", "unsafe", "unsized", "use", "virtual", "where", "while", "yield"
    };

    /// <summary>Returns the snake case form, as it can stand inside a longer name.</summary>
    public static string SnakeCase(string name)
    {
        StringBuilder text = new(name.Length + 4);
        for (int i = 0; i < name.Length; i++)
        {
            if (char.IsUpper(name[i]) && i > 0)
            {
                _ = text.Append('_');
            }
            _ = text.Append(char.ToLowerInvariant(name[i]));
        }
        return text.ToString();
    }

    /// <summary>Returns the name of a struct field, escaped where Rust reserves it.</summary>
    public static string Field(string name)
    {
        string snake = SnakeCase(name);
        return snake is "self" or "super" or "crate" ? snake + "_" : s_keywords.Contains(snake) ? "r#" + snake : snake;
    }
}
