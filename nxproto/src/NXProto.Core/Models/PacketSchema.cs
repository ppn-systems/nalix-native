// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NXProto.Core.Models;

/// <summary>
/// The wire format of a packet: its fields in the order they are written.
/// </summary>
public sealed record PacketSchema(string Name, string FullName, ushort OpCode, IReadOnlyList<FieldSchema> Fields)
{
    /// <summary>Smallest size of the packet in bytes; its only size when it has no variable fields.</summary>
    public int MinimumSize => this.Fields.Sum(f => f.MinimumSize);

    /// <summary>Whether packets differ in size.</summary>
    public bool HasVariableFields => this.Fields.Any(f => f.IsVariable);

    /// <summary>
    /// Throws when the schema cannot describe a packet.
    /// </summary>
    public void Validate()
    {
        if (string.IsNullOrWhiteSpace(this.Name))
        {
            throw new InvalidOperationException("Packet name cannot be null or whitespace.");
        }

        HashSet<int> orders = [];
        HashSet<string> names = new(StringComparer.Ordinal);
        foreach (FieldSchema field in this.Fields)
        {
            if (!orders.Add(field.Order))
            {
                throw new InvalidOperationException($"Duplicate field order '{field.Order}' detected in packet '{this.Name}'.");
            }

            if (!names.Add(field.Name))
            {
                throw new InvalidOperationException($"Duplicate field name '{field.Name}' detected in packet '{this.Name}'.");
            }
        }
    }
}
