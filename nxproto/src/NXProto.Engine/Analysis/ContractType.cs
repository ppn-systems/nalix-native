// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NXProto.Engine.Analysis;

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

    /// <inheritdoc/>
    public override string ToString() => this.FullName == Array
        ? $"{this.Arguments[0]}[]"
        : this.Arguments.Count == 0 ? this.FullName : $"{this.FullName}<{string.Join(", ", this.Arguments)}>";
}

/// <summary>
/// A field or property with a serialization attribute.
/// </summary>
/// <param name="Name">Name as declared.</param>
/// <param name="Type">Declared type.</param>
/// <param name="Order">Argument of the attribute.</param>
/// <param name="IsHeader">Whether the attribute is <c>SerializeHeader</c>: such members come before all others.</param>
public sealed record ContractMember(string Name, ContractType Type, int Order, bool IsHeader);
