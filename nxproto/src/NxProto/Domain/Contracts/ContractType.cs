// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Domain.Contracts;

/// <summary>
/// A C# type as a contract mentions it, read from source or from metadata. Enums appear as their underlying type.
/// </summary>
/// <param name="FullName">Name with namespace and without generic arity, such as <c>System.Collections.Generic.List</c>.</param>
/// <param name="Arguments">Generic arguments, or the element type of an array.</param>
public sealed record ContractType(string FullName, params IReadOnlyList<ContractType> Arguments)
{
    /// <summary>The <see cref="FullName"/> of single-dimensional arrays.</summary>
    public const string Array = "[]";

    /// <summary>Name without the namespace.</summary>
    public string Name => this.FullName[(this.FullName.LastIndexOf('.') + 1)..];

    /// <summary>Whether both are the same type with the same arguments.</summary>
    public bool Equals(ContractType? other)
        => other is not null && this.FullName == other.FullName && this.Arguments.SequenceEqual(other.Arguments);

    /// <inheritdoc/>
    public override int GetHashCode() => HashCode.Combine(this.FullName, this.Arguments.Count);

    /// <inheritdoc/>
    public override string ToString() => this.FullName == Array
        ? $"{this.Arguments[0]}[]"
        : this.Arguments.Count == 0 ? this.FullName : $"{this.FullName}<{string.Join(", ", this.Arguments)}>";
}
