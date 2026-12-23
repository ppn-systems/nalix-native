// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Contracts;

namespace NxProto.Infrastructure.Contracts;

/// <summary>
/// A field or property as one class or struct declares it.
/// </summary>
/// <param name="Name">Name as declared.</param>
/// <param name="Describe">Returns the type. Only called for members that are serialized.</param>
internal sealed record DeclaredMember(string Name, Func<ContractType> Describe)
{
    /// <summary>The documentation of the member in one line, or an empty text.</summary>
    public string Summary { get; init; } = "";

    /// <summary>Whether the type holds no references anywhere.</summary>
    public bool IsUnmanaged { get; init; }

    /// <summary>Whether this is a property.</summary>
    public bool IsProperty { get; init; }

    /// <summary>Whether this is a property that overrides that of a base class.</summary>
    public bool IsOverride { get; init; }

    /// <summary>Whether the member is public or internal.</summary>
    public bool IsVisible { get; init; }

    /// <summary>Whether the member itself has <c>[SerializeIgnore]</c>.</summary>
    public bool IsIgnored { get; init; }

    /// <summary>Whether the member itself has <c>[SerializeDynamicSize]</c>.</summary>
    public bool HasSizeHint { get; init; }

    /// <summary>Order in the member's own <c>[SerializeHeader]</c>.</summary>
    public int? HeaderOrder { get; init; }

    /// <summary>Order in the member's own <c>[SerializeOrder]</c>.</summary>
    public int? Order { get; init; }

    /// <summary>Whether the member itself has an attribute that puts it into the packet.</summary>
    public bool IsMarked => this.HeaderOrder is not null || this.Order is not null || this.HasSizeHint;
}
