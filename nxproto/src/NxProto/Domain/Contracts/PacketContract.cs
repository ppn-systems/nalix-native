// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Domain.Contracts;

/// <summary>
/// A packet class as declared in C#.
/// </summary>
/// <param name="Name">Name of the class.</param>
/// <param name="FullName">Name with namespace, for messages.</param>
/// <param name="Opcode">Static opcode, or 0 when the class declares none.</param>
/// <param name="Members">Serialized members in any order.</param>
public sealed record PacketContract(string Name, string FullName, ushort Opcode, IReadOnlyList<ContractMember> Members)
{
    /// <summary>The documentation of the class in one line, or an empty text.</summary>
    public string Summary { get; init; } = "";
}
