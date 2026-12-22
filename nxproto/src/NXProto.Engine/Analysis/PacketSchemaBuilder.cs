// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NXProto.Core.Models;

namespace NXProto.Engine.Analysis;

/// <summary>
/// Turns contract members into packet schemas, wherever the members were read from.
/// </summary>
internal sealed class PacketSchemaBuilder
{
    private const string NullableName = "System.Nullable";

    private readonly List<PacketSchema> _packets = [];
    private readonly List<string> _problems = [];

    /// <summary>Adds a packet.</summary>
    public void Add(string name, string fullName, ushort opCode, IEnumerable<ContractMember> members)
    {
        ArgumentNullException.ThrowIfNull(members);

        ContractMember[] ordered = [.. members.OrderBy(m => m.IsHeader ? 0 : 1).ThenBy(m => m.Order)];
        List<FieldSchema> fields = [];
        for (int i = 0; i < ordered.Length; i++)
        {
            ContractMember member = ordered[i];
            bool isNullable = member.Type.FullName == NullableName;
            ContractType type = isNullable ? member.Type.Arguments[0] : member.Type;

            if (WireTypeResolver.Resolve(type) is not { } wireType)
            {
                _problems.Add($"{fullName}.{member.Name}: type '{member.Type}' has no generated wire format");
                continue;
            }

            if (i > 0 && ordered[i - 1].IsHeader == member.IsHeader && ordered[i - 1].Order == member.Order)
            {
                _problems.Add($"{fullName}: '{ordered[i - 1].Name}' and '{member.Name}' share order {member.Order}");
            }

            // Header and payload members are numbered separately in a contract; the schema has one sequence.
            fields.Add(new FieldSchema(ToPascalCase(member.Name), wireType, i, isNullable));
        }

        if (!fields.Exists(f => f.IsHeader))
        {
            fields.Insert(0, FieldSchema.Header);
        }

        _packets.Add(new PacketSchema(name, fullName, opCode, fields));
    }

    /// <summary>Returns the packets added, or throws and names every field that cannot be generated correctly.</summary>
    public List<PacketSchema> Build()
    {
        if (_problems.Count > 0)
        {
            throw new NotSupportedException(
                "The contracts cannot be generated:" + string.Concat(_problems.Select(p => Environment.NewLine + "  - " + p)));
        }

        foreach (PacketSchema packet in _packets)
        {
            packet.Validate();
        }

        return _packets;
    }

    private static string ToPascalCase(string name)
    {
        string trimmed = name.TrimStart('_');
        return trimmed.Length == 0 ? name : char.ToUpperInvariant(trimmed[0]) + trimmed[1..];
    }
}
