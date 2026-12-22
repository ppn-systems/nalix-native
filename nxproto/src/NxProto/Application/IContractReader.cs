// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Contracts;

namespace NxProto.Application;

/// <summary>
/// Finds packet contracts in a C# project or assembly.
/// </summary>
public interface IContractReader
{
    /// <summary>Whether the file at <paramref name="path"/> is of the kind this reader understands.</summary>
    bool CanRead(string path);

    /// <summary>Returns every packet contract in the file at <paramref name="path"/>.</summary>
    Task<IReadOnlyList<PacketContract>> ReadAsync(string path, CancellationToken cancellationToken = default);
}
