// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Wire;

namespace NxProto.Domain.Schemas;

/// <summary>
/// The wire format of a packet: its fields in the order they are written. Always valid.
/// </summary>
public sealed record PacketSchema
{
    /// <summary>Creates a schema.</summary>
    /// <exception cref="ArgumentException">The name is empty, or two fields share a name.</exception>
    public PacketSchema(string name, ushort opcode, IReadOnlyList<WireField> fields)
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

    /// <summary>What the contract says about the packet, in one line; empty when it says nothing.</summary>
    public string Summary { get; init; } = "";

    /// <summary>Fields in wire order, header included.</summary>
    public IReadOnlyList<WireField> Fields { get; }

    /// <summary>Smallest size of the packet in bytes; its only size when it has no variable fields.</summary>
    public int MinimumSize => this.Fields.Sum(f => f.Type.MinimumSize);

    /// <summary>Whether packets differ in size.</summary>
    public bool IsVariable => this.Fields.Any(f => f.Type.IsVariable);

    /// <summary>Whether the packet marks the last one of a stream, as <c>IPacketStreamable</c> does.</summary>
    public bool EndsStream => this.HasFlag("IsEndOfStream");

    /// <summary>Whether the last packet of a stream tells that it holds no data, as <c>IPacketStreamTerminator</c> does.</summary>
    public bool HasTerminator => this.EndsStream && this.HasFlag("IsTerminator");

    /// <summary>Returns the packets that can be told by their opcode. A packet without one of its own has 0.</summary>
    public static IReadOnlyList<PacketSchema> WithOpcode(IEnumerable<PacketSchema> packets) => [.. packets.Where(p => p.Opcode != 0)];

    /// <summary>Returns the largest opcode that none of the packets has.</summary>
    public static ushort FindFreeOpcode(IEnumerable<PacketSchema> packets)
    {
        HashSet<ushort> used = [.. packets.Select(p => p.Opcode)];
        ushort free = ushort.MaxValue;
        while (used.Contains(free))
        {
            free--;
        }
        return free;
    }

    private bool HasFlag(string name) => this.Fields.Any(f => f.Name == name && f.Type is WireType.Scalar { Kind: ScalarKind.Bool });

    /// <summary>
    /// Returns every type that occurs in <paramref name="packets"/> once, and those a type is made of before that type.
    /// </summary>
    public static List<WireType> TypesIn(IEnumerable<PacketSchema> packets)
    {
        ArgumentNullException.ThrowIfNull(packets);
        List<WireType> types = [];
        HashSet<WireType> seen = [];
        foreach (WireField field in packets.SelectMany(p => p.Fields))
        {
            Visit(field.Type);
        }
        return types;

        void Visit(WireType type)
        {
            if (seen.Add(type))
            {
                foreach (WireType part in type.Parts)
                {
                    Visit(part);
                }
                types.Add(type);
            }
        }
    }
}
