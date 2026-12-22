// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain;
using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;

namespace NxProto.Infrastructure.Generators;

/// <summary>
/// Finds names that are different in C# but not in the generated code, or that the generated code needs for itself.
/// </summary>
internal static class GeneratedNames
{
    /// <param name="packets">The packets to generate.</param>
    /// <param name="taken">Type names that the generated code uses itself.</param>
    /// <param name="typeName">Returns the name that has to be unique for a type.</param>
    /// <param name="memberName">Returns the name of a member in the generated code.</param>
    /// <exception cref="InvalidContractException">Some names cannot be used; it names all of them.</exception>
    public static void Check(
        IReadOnlyList<PacketSchema> packets, IEnumerable<string> taken, Func<string, string> typeName, Func<string, string> memberName)
    {
        List<(string Name, IReadOnlyList<WireField> Fields)> types =
        [
            .. PacketSchema.TypesIn(packets).OfType<WireType.Composite>().Select(c => (c.Name, c.Fields)),
            .. packets.Select(p => (p.Name, p.Fields))
        ];
        HashSet<string> used = [.. taken.Select(typeName)];
        List<string> problems =
        [
            .. types.Where(t => used.Contains(typeName(t.Name)))
                .Select(t => $"{t.Name}: the generated code has a type of this name itself; the type needs another name"),
            .. FindShared(types.Select(t => t.Name), typeName).Select(names => $"{names} have the same name in the generated code"),
            .. types.SelectMany(t => FindShared(t.Fields.Where(f => !f.IsPadding).Select(f => f.Name), memberName)
                .Select(names => $"{t.Name}: {names} have the same name in the generated code"))
        ];
        if (problems.Count > 0)
        {
            throw new InvalidContractException(problems);
        }
    }

    private static IEnumerable<string> FindShared(IEnumerable<string> names, Func<string, string> key)
        => names.GroupBy(key, StringComparer.Ordinal).Where(g => g.Count() > 1)
            .Select(g => string.Join(" and ", g.Select(name => $"'{name}'")));
}
