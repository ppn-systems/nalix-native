// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Domain.Contracts;

/// <summary>
/// A field or property with a serialization attribute.
/// </summary>
/// <param name="Name">Name as declared.</param>
/// <param name="Type">Declared type.</param>
/// <param name="Order">Argument of the attribute.</param>
/// <param name="IsHeader">Whether the attribute is <c>SerializeHeader</c>: such members come before all others.</param>
public sealed record ContractMember(string Name, ContractType Type, int Order, bool IsHeader);
