// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Domain.Contracts;

/// <summary>
/// An interface with <c>[RpcService]</c> as declared in C#.
/// </summary>
/// <param name="Name">Name of the interface.</param>
/// <param name="FullName">Name with namespace, for messages.</param>
/// <param name="Methods">Its methods, then those of the interfaces it extends.</param>
public sealed record ServiceContract(string Name, string FullName, IReadOnlyList<ServiceMethod> Methods)
{
    /// <summary>The documentation of the interface in one line, or an empty text.</summary>
    public string Summary { get; init; } = "";

    /// <summary>Whether the interface has type parameters, or is inside a type that has some.</summary>
    public bool IsGeneric { get; init; }
}

/// <summary>
/// A method of a <see cref="ServiceContract"/>. Its types have no members, only names with those of the types around them.
/// </summary>
/// <param name="Name">Name as declared.</param>
/// <param name="Returns">What it returns.</param>
/// <param name="Parameters">Types of its parameters.</param>
public sealed record ServiceMethod(string Name, ContractType Returns, IReadOnlyList<ContractType> Parameters)
{
    /// <summary>The documentation of the method in one line, or an empty text.</summary>
    public string Summary { get; init; } = "";

    /// <summary>Whether the method has type parameters.</summary>
    public bool IsGeneric { get; init; }
}
