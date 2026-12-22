// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Wire;

namespace NxProto.Domain.Schemas;

/// <summary>
/// One serialized field of a packet.
/// </summary>
/// <param name="Name">Name in Pascal case.</param>
/// <param name="Type">Wire format of the value.</param>
/// <param name="IsNullable">Whether a presence byte (0 or 1) comes first and the value only follows a 1.</param>
public sealed record PacketField(string Name, WireType Type, bool IsNullable = false)
{
    /// <summary>The header every packet starts with.</summary>
    public static PacketField Header { get; } = new("Header", new WireType.Header());

    /// <summary>Whether this is the packet header.</summary>
    public bool IsHeader => this.Type is WireType.Header;

    /// <summary>Whether packets differ in the space this field takes.</summary>
    public bool IsVariable => this.IsNullable || this.Type.IsVariable;

    /// <summary>Smallest number of bytes the field takes.</summary>
    public int MinimumSize => this.IsNullable ? 1 : this.Type.MinimumSize;
}
