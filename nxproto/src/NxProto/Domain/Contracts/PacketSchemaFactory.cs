// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;

namespace NxProto.Domain.Contracts;

/// <summary>
/// Turns C# contracts into packet schemas.
/// </summary>
public static class PacketSchemaFactory
{
    private const string Nullable = "System.Nullable";

    /// <summary>Returns the schema of every contract.</summary>
    /// <exception cref="InvalidContractException">Some contracts cannot be generated; it names all of them.</exception>
    public static List<PacketSchema> Create(IEnumerable<PacketContract> contracts)
    {
        ArgumentNullException.ThrowIfNull(contracts);

        List<string> problems = [];
        List<PacketSchema> schemas = [];
        foreach (PacketContract contract in contracts)
        {
            int known = problems.Count;
            List<PacketField> fields = CreateFields(contract, problems);
            if (problems.Count == known)
            {
                schemas.Add(new PacketSchema(contract.Name, contract.Opcode, fields));
            }
        }

        return problems.Count == 0 ? schemas : throw new InvalidContractException(problems);
    }

    private static List<PacketField> CreateFields(PacketContract contract, List<string> problems)
    {
        // Header and payload members are numbered separately.
        foreach (IGrouping<(bool, int Order), ContractMember> shared in contract.Members
            .GroupBy(m => (m.IsHeader, m.Order)).Where(g => g.Count() > 1))
        {
            string names = string.Join(" and ", shared.Select(m => $"'{m.Name}'"));
            problems.Add($"{contract.FullName}: {names} share order {shared.Key.Order}");
        }

        List<PacketField> fields = [];
        foreach (ContractMember member in contract.Members.OrderBy(m => m.IsHeader ? 0 : 1).ThenBy(m => m.Order))
        {
            bool isNullable = member.Type.FullName == Nullable;
            string name = ToPascalCase(member.Name);
            if (WireTypeMapper.Map(isNullable ? member.Type.Arguments[0] : member.Type) is not { } type)
            {
                problems.Add($"{contract.FullName}.{member.Name}: type '{member.Type}' has no wire format");
            }
            else if (fields.Exists(f => f.Name == name))
            {
                problems.Add($"{contract.FullName}: several members are named '{name}'");
            }
            else
            {
                fields.Add(new PacketField(name, type, isNullable));
            }
        }

        if (!fields.Exists(f => f.IsHeader))
        {
            fields.Insert(0, PacketField.Header);
        }
        return fields;
    }

    private static string ToPascalCase(string name)
    {
        string trimmed = name.TrimStart('_');
        return trimmed.Length == 0 ? name : char.ToUpperInvariant(trimmed[0]) + trimmed[1..];
    }
}
