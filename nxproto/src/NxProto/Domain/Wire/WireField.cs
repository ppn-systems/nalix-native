// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Domain.Wire;

/// <summary>
/// A named value inside a packet or a structure.
/// </summary>
/// <param name="Name">Name in Pascal case; empty for <see cref="WireType.Padding"/>.</param>
/// <param name="Type">Wire format of the value.</param>
public sealed record WireField(string Name, WireType Type)
{
    /// <summary>What the contract says about the member, in one line; empty when it says nothing.</summary>
    public string Summary { get; init; } = "";

    /// <summary>The header every packet starts with.</summary>
    public static WireField Header { get; } = new("Header", new WireType.Header());

    /// <summary>Whether this is the packet header.</summary>
    public bool IsHeader => this.Type is WireType.Header;

    /// <summary>Whether these are bytes without a meaning, which no type in the generated code shows.</summary>
    public bool IsPadding => this.Type is WireType.Padding;
}
