// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;

namespace NxProto.Domain.Contracts;

/// <summary>
/// Turns C# contracts into schemas.
/// </summary>
public static class PacketSchemaFactory
{
    /// <summary>Returns the schema of every packet.</summary>
    /// <exception cref="InvalidContractException">Some packets cannot be generated; it names all of them.</exception>
    public static List<PacketSchema> Create(IEnumerable<PacketContract> contracts) => Create(contracts, []).Packets;

    /// <summary>Returns the schema of every packet and of every service that uses them.</summary>
    /// <exception cref="InvalidContractException">Some contracts cannot be generated; it names all of them.</exception>
    public static (List<PacketSchema> Packets, List<ServiceSchema> Services) Create(
        IEnumerable<PacketContract> contracts, IEnumerable<ServiceContract> services)
    {
        ArgumentNullException.ThrowIfNull(contracts);
        ArgumentNullException.ThrowIfNull(services);

        PacketContract[] all = [.. contracts];
        List<string> problems = [];
        List<PacketSchema> schemas = [];
        Dictionary<string, PacketSchema?> byName = [];
        foreach (PacketContract contract in all)
        {
            byName[contract.FullName] = null;
            int known = problems.Count;
            List<WireField> fields = CreateFields(contract, problems);
            if (problems.Count == known)
            {
                schemas.Add(new PacketSchema(contract.Name, contract.Opcode, fields) { Summary = contract.Summary });
                byName[contract.FullName] = schemas[^1];
            }
        }

        problems.AddRange(FindSharedOpcodes(all));
        problems.AddRange(FindSharedNames(schemas));
        List<ServiceSchema> calls = ServiceSchemaFactory.Create(services, byName, problems);
        return problems.Count == 0 ? (schemas, calls) : throw new InvalidContractException(problems);
    }

    private static List<WireField> CreateFields(PacketContract contract, List<string> problems)
    {
        // Header and payload members are numbered separately.
        foreach (IGrouping<(bool, int Order), ContractMember> shared in contract.Members
            .Where(m => m.Order != ContractMember.Unordered)
            .GroupBy(m => (m.IsHeader, m.Order)).Where(g => g.Count() > 1))
        {
            string names = string.Join(" and ", shared.Select(m => $"'{m.Name}'"));
            problems.Add($"{contract.FullName}: {names} share order {shared.Key.Order}");
        }

        List<WireField> fields = contract.Members.Any(m => WireTypeMapper.Map(m) is WireType.Header) ? [] : [WireField.Header];
        foreach (ContractMember member in contract.Members.OrderBy(m => m.IsHeader ? 0 : 1).ThenBy(m => m.Order))
        {
            string name = TypeNames.Member(member.Name);
            if (WireTypeMapper.Map(member) is not { } type)
            {
                problems.Add($"{contract.FullName}.{member.Name}: {Explain(member)}");
            }
            else if (fields.Exists(f => f.Name == name))
            {
                problems.Add($"{contract.FullName}: several members are named '{name}'");
            }
            else
            {
                fields.Add(new WireField(name, type) { Summary = type is WireType.Header ? "" : member.Summary });
            }
        }

        return fields;
    }

    private static string Explain(ContractMember member)
    {
        ContractType type = member.Type;
        ContractType culprit = WireTypeMapper.FindUnsupported(member);
        string cause = culprit.Equals(type) ? "" : $" because of '{culprit}'";
        string advice = culprit.FullName == ContractType.Tuple || culprit.Memory.Count > 0
            ? ". Nalix copies it from memory, so its layout is up to .NET: use a type with [GenerateFormatter] instead"
            : "";
        return $"type '{type}' has no wire format{cause}{advice}";
    }

    private static string? NameOf(WireType type) => type switch
    {
        WireType.Composite composite => composite.Name,
        WireType.Enumeration enumeration => enumeration.Name,
        _ => null
    };

    // Without an opcode of their own, packets have one each.
    private static IEnumerable<string> FindSharedOpcodes(PacketContract[] contracts)
        => contracts.Where(c => c.Opcode != 0).GroupBy(c => c.Opcode).Where(g => g.Count() > 1)
            .Select(g => $"{string.Join(" and ", g.Select(c => c.FullName))} share opcode 0x{g.Key:X4}");

    // All types of the generated code live in one place, whatever namespace they come from.
    private static IEnumerable<string> FindSharedNames(List<PacketSchema> schemas)
        => schemas.Select(s => s.Name)
            .Concat(PacketSchema.TypesIn(schemas).Select(NameOf).OfType<string>())
            .GroupBy(name => name, StringComparer.Ordinal).Where(g => g.Count() > 1)
            .Select(g => $"Several types are named '{g.Key}'");
}
