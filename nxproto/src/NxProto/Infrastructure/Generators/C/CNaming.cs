// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;

namespace NxProto.Infrastructure.Generators.C;

/// <summary>
/// Turns contract names into C names.
/// </summary>
internal static class CNaming
{
    // Also those of C++, because the header can be included there.
    private static readonly HashSet<string> s_reserved = new(StringComparer.Ordinal)
    {
        "alignas", "alignof", "and", "asm", "auto", "bool", "break", "case", "catch", "char", "class", "concept", "const",
        "constexpr", "continue", "decltype", "default", "delete", "do", "double", "else", "enum", "explicit", "export",
        "extern", "false", "float", "for", "friend", "goto", "if", "inline", "int", "long", "mutable", "namespace", "new",
        "noexcept", "not", "nullptr", "operator", "or", "private", "protected", "public", "register", "requires",
        "restrict", "return", "short", "signed", "sizeof", "static", "struct", "switch", "template", "this", "throw",
        "true", "try", "typedef", "typeid", "typename", "typeof", "union", "unsigned", "using", "virtual", "void",
        "volatile", "while", "xor"
    };

    /// <summary>Returns the types that the code for some packets needs besides those of the contracts.</summary>
    public static IEnumerable<string> TypesFor(IReadOnlyList<PacketSchema> packets)
    {
        yield return "PacketHeader";
        yield return "NxReader";
        yield return "NxWriter";
        foreach (WireType type in PacketSchema.TypesIn(packets).Where(t => t is not (WireType.Composite or WireType.Padding)))
        {
            yield return CTypeMapper.Of(type).Name;
            if (type is WireType.Map map)
            {
                yield return CTypeMapper.EntryName(map);
            }
        }
    }

    /// <summary>Returns what the functions of a packet start with.</summary>
    public static string Function(string packet) => CaseStyle.Snake(packet);

    /// <summary>Returns what the macros of a packet start with.</summary>
    public static string Macro(string packet) => CaseStyle.Snake(packet).ToUpperInvariant();

    /// <summary>Returns the name of a struct member, changed where C or C++ reserves it.</summary>
    public static string Field(string name)
    {
        string snake = CaseStyle.Snake(name);
        return s_reserved.Contains(snake) ? snake + "_" : snake;
    }
}
