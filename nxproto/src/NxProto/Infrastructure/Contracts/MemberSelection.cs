// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Contracts;

namespace NxProto.Infrastructure.Contracts;

/// <summary>
/// Decides which members Nalix serializes, by the rules of its formatter generator (SerializationMember.Resolve).
/// </summary>
internal static class MemberSelection
{
    /// <summary>Returns the serialized members, those of base classes first.</summary>
    /// <param name="levels">Members of the type, then of its base class and so on, each as declared.</param>
    public static List<ContractMember> Select(IReadOnlyList<IReadOnlyList<DeclaredMember>> levels)
    {
        List<ContractMember> selected = [];
        HashSet<string> overridden = new(StringComparer.Ordinal);
        for (int i = 0; i < levels.Count; i++)
        {
            List<ContractMember> own = [];
            foreach (DeclaredMember member in levels[i].Where(m => !(m.IsProperty && overridden.Contains(m.Name)) && IsSerialized(m, levels, i)))
            {
                int? header = FindOrder(member, levels, i, m => m.HeaderOrder);
                int order = header ?? FindOrder(member, levels, i, m => m.Order) ?? ContractMember.Unordered;
                own.Add(new ContractMember(member.Name, member.Describe(), order, header is not null) {
                    IsUnmanaged = member.IsUnmanaged,
                    Summary = member.Summary
                });
                if (member.IsOverride)
                {
                    _ = overridden.Add(member.Name);
                }
            }
            selected.InsertRange(0, own);
        }
        return [.. selected.OrderBy(m => m.IsHeader ? 0 : 1).ThenBy(m => m.Order)];
    }

    private static bool IsSerialized(DeclaredMember member, IReadOnlyList<IReadOnlyList<DeclaredMember>> levels, int level)
    {
        // An attribute on the member itself outweighs [SerializeIgnore]; one it inherits does not.
        bool isIgnored = member.IsIgnored || BackingField(member, levels[level])?.IsIgnored == true;
        if (isIgnored && !member.IsMarked)
        {
            return false;
        }

        // A private field is serialized through the property that wraps it.
        if (!member.IsProperty && !member.IsVisible && levels[level].Any(p => BackingField(p, levels[level]) == member))
        {
            return false;
        }

        return member.IsVisible || FindOrder(member, levels, level, m => m.IsMarked ? 0 : null) is not null;
    }

    // A property inherits the attribute of its backing field, then that of the property it overrides.
    private static int? FindOrder(
        DeclaredMember member, IReadOnlyList<IReadOnlyList<DeclaredMember>> levels, int level, Func<DeclaredMember, int?> order)
    {
        if (order(member) is { } own)
        {
            return own;
        }
        if (BackingField(member, levels[level]) is { } field && order(field) is { } inherited)
        {
            return inherited;
        }
        if (member.IsOverride)
        {
            for (int i = level + 1; i < levels.Count; i++)
            {
                if (levels[i].FirstOrDefault(m => m.IsProperty && m.Name == member.Name) is { } overridden)
                {
                    return FindOrder(overridden, levels, i, order);
                }
            }
        }
        return null;
    }

    private static DeclaredMember? BackingField(DeclaredMember property, IReadOnlyList<DeclaredMember> members)
    {
        if (!property.IsProperty)
        {
            return null;
        }
        string camel = char.ToLowerInvariant(property.Name[0]) + property.Name[1..];
        return members.FirstOrDefault(m => !m.IsProperty
            && (m.Name == $"<{property.Name}>k__BackingField" || m.Name == "_" + property.Name || m.Name == "_" + camel));
    }
}
