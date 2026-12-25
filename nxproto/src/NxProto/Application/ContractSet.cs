// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Contracts;

namespace NxProto.Application;

/// <summary>
/// What a project or an assembly declares.
/// </summary>
/// <param name="Packets">Its packets.</param>
/// <param name="Services">Its services.</param>
public sealed record ContractSet(IReadOnlyList<PacketContract> Packets, IReadOnlyList<ServiceContract> Services)
{
    /// <summary>Full paths of the projects it refers to that have packets of their own, which are not among these.</summary>
    public IReadOnlyList<string> OtherProjects { get; init; } = [];
}
