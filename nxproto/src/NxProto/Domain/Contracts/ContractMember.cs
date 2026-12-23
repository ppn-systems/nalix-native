// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Domain.Contracts;

/// <summary>
/// A field or property that Nalix serializes.
/// </summary>
/// <param name="Name">Name as declared.</param>
/// <param name="Type">Declared type.</param>
/// <param name="Order">Argument of the attribute, or <see cref="Unordered"/>.</param>
/// <param name="IsHeader">Whether the attribute is <c>SerializeHeader</c>: such members come before all others.</param>
public sealed record ContractMember(string Name, ContractType Type, int Order, bool IsHeader)
{
    /// <summary>Order of members without an attribute: after all others, as declared.</summary>
    public const int Unordered = int.MaxValue;

    /// <summary>The documentation of the member in one line, or an empty text.</summary>
    public string Summary { get; init; } = "";

    /// <summary>Whether the type holds no references anywhere: Nalix then copies a tuple from memory.</summary>
    public bool IsUnmanaged { get; init; }
}
