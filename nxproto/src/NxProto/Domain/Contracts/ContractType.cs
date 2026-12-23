// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Domain.Contracts;

/// <summary>
/// A C# type as a contract mentions it, read from source or from metadata.
/// </summary>
/// <param name="FullName">Name with namespace and without generic arity, such as <c>System.Collections.Generic.List</c>.</param>
/// <param name="Arguments">Generic arguments, or the element type of an array.</param>
public sealed record ContractType(string FullName, params IReadOnlyList<ContractType> Arguments)
{
    /// <summary>The <see cref="FullName"/> of single-dimensional arrays.</summary>
    public const string Array = "[]";

    /// <summary>The <see cref="FullName"/> of tuples.</summary>
    public const string Tuple = "System.ValueTuple";

    /// <summary>Name without the namespace.</summary>
    public string Name => this.FullName[(this.FullName.LastIndexOf('.') + 1)..];

    /// <summary>
    /// What a class or struct with <c>[GenerateFormatter]</c> consists of; empty for every other type.
    /// </summary>
    public List<ContractMember> Members { get; init; } = [];

    /// <summary>
    /// The fields of a struct without <c>[GenerateFormatter]</c>, which Nalix copies from memory; empty for other types.
    /// </summary>
    public List<ContractMember> Memory { get; init; } = [];

    /// <summary>What an enum consists of; null for every other type.</summary>
    public ContractEnumeration? Enumeration { get; init; }

    /// <summary>The documentation of the type in one line, or an empty text.</summary>
    public string Summary { get; init; } = "";

    /// <summary>Limit for the alignment of <see cref="Memory"/>, as in <c>StructLayout.Pack</c>.</summary>
    public int Pack { get; init; } = DefaultPack;

    /// <summary>The <see cref="Pack"/> of structs that set none: nothing has a larger alignment.</summary>
    public const int DefaultPack = 16;

    /// <summary>Whether both are the same type with the same arguments and members.</summary>
    public bool Equals(ContractType? other)
        => other is not null && this.FullName == other.FullName && this.Pack == other.Pack && Equals(this.Enumeration, other.Enumeration)
        && this.Arguments.SequenceEqual(other.Arguments)
        && this.Members.SequenceEqual(other.Members) && this.Memory.SequenceEqual(other.Memory);

    /// <inheritdoc/>
    public override int GetHashCode() => HashCode.Combine(this.FullName, this.Arguments.Count);

    /// <inheritdoc/>
    public override string ToString() => this.FullName == Array
        ? $"{this.Arguments[0]}[]"
        : this.Arguments.Count == 0 ? this.FullName : $"{this.FullName}<{string.Join(", ", this.Arguments)}>";
}
