// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NXProto.Core.Models;

/// <summary>
/// One serialized field of a packet.
/// </summary>
/// <param name="Name">Name in Pascal case.</param>
/// <param name="Type">Wire format of the value.</param>
/// <param name="Order">Position given in the contract.</param>
/// <param name="IsNullable">Whether a presence byte (0 or 1) comes first and the value only follows a 1.</param>
public sealed record FieldSchema(string Name, WireType Type, int Order, bool IsNullable = false)
{
    /// <summary>The header every packet starts with.</summary>
    public static FieldSchema Header { get; } = new("Header", new WireType.Header(), -1);

    /// <summary>Whether this is the packet header.</summary>
    public bool IsHeader => this.Type is WireType.Header;

    /// <summary>Whether packets differ in the space this field takes.</summary>
    public bool IsVariable => this.IsNullable || this.Type.IsVariable;

    /// <summary>Smallest number of bytes the field takes.</summary>
    public int MinimumSize => this.IsNullable ? 1 : this.Type.MinimumSize;
}
