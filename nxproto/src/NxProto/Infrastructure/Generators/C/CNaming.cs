// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Text.RegularExpressions;
using NxProto.Domain;
using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;

namespace NxProto.Infrastructure.Generators.C;

/// <summary>
/// Turns contract names into C names.
/// </summary>
internal static partial class CNaming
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
        yield return "NxFrame";
        yield return "NxReader";
        yield return "NxWriter";
        foreach (WireType type in PacketSchema.TypesIn(packets).Where(t => t is not (WireType.Composite or WireType.Enumeration or WireType.Padding)))
        {
            yield return CTypeMapper.Of(type).Name;
            if (type is WireType.Opaque { Kind: OpaqueKind.DateTimeOffset })
            {
                yield return nameof(OpaqueKind.DateTime);
            }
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

    /// <summary>Returns the name of the constant for a value of an enumeration.</summary>
    public static string Constant(WireType.Enumeration enumeration, WireEnumValue value) => $"{Macro(enumeration.Name)}_{Macro(value.Name)}";

    /// <summary>Finds constants with the same name, as all of them live in one place, or with that of one of C.</summary>
    /// <exception cref="InvalidContractException">Some names cannot be used; it names all of them.</exception>
    public static void CheckConstants(IReadOnlyList<PacketSchema> packets)
    {
        string[] problems =
        [
            .. PacketSchema.TypesIn(packets).OfType<WireType.Enumeration>()
                .SelectMany(e => e.Values.Select(v => (Name: Constant(e, v), Source: $"{e.Name}.{v.Name}")))
                .Concat(packets.Select(p => (Name: Macro(p.Name) + "_OPCODE", Source: p.Name)))
                .Concat(packets.Select(p => (Name: Macro(p.Name) + "_MIN_SIZE", Source: p.Name)))
                .GroupBy(c => c.Name, StringComparer.Ordinal)
                .Where(g => g.Count() > 1 || ConstantOfC().IsMatch(g.Key))
                .Select(g => $"{string.Join(" and ", g.Select(c => c.Source))}: '{g.Key}' is taken in the generated code")
        ];
        if (problems.Length > 0)
        {
            throw new InvalidContractException(problems);
        }
    }

    // Those of the headers that packets.h includes, and its own.
    [GeneratedRegex("^(PACKET_HEADER_SIZE|(SIZE|PTRDIFF|WCHAR|WINT|SIG_ATOMIC|U?INT(PTR|MAX|_?(LEAST|FAST)?_?[0-9]+))_(MIN|MAX|WIDTH|C))$")]
    private static partial Regex ConstantOfC();

    /// <summary>Returns the name of a struct member, changed where C or C++ reserves it.</summary>
    public static string Field(string name)
    {
        string snake = CaseStyle.Snake(name);
        return s_reserved.Contains(snake) ? snake + "_" : snake;
    }
}
