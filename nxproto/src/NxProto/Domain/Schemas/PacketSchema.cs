// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Domain.Schemas;

/// <summary>
/// The wire format of a packet: its fields in the order they are written. Always valid.
/// </summary>
public sealed record PacketSchema
{
    /// <summary>Creates a schema.</summary>
    /// <exception cref="ArgumentException">The name is empty, or two fields share a name.</exception>
    public PacketSchema(string name, ushort opcode, IReadOnlyList<PacketField> fields)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        ArgumentNullException.ThrowIfNull(fields);
        if (fields.GroupBy(f => f.Name, StringComparer.Ordinal).FirstOrDefault(g => g.Count() > 1) is { } shared)
        {
            throw new ArgumentException($"Packet '{name}' has several fields named '{shared.Key}'.", nameof(fields));
        }

        this.Name = name;
        this.Opcode = opcode;
        this.Fields = fields;
    }

    /// <summary>Name in Pascal case.</summary>
    public string Name { get; }

    /// <summary>Number that identifies the packet on the wire.</summary>
    public ushort Opcode { get; }

    /// <summary>Fields in wire order, header included.</summary>
    public IReadOnlyList<PacketField> Fields { get; }

    /// <summary>Smallest size of the packet in bytes; its only size when it has no variable fields.</summary>
    public int MinimumSize => this.Fields.Sum(f => f.MinimumSize);

    /// <summary>Whether packets differ in size.</summary>
    public bool IsVariable => this.Fields.Any(f => f.IsVariable);
}
