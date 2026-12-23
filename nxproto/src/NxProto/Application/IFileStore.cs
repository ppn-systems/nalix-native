// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Application;

/// <summary>
/// Keeps generated files.
/// </summary>
public interface IFileStore
{
    /// <summary>Writes a file below <paramref name="directory"/>, replacing one that exists.</summary>
    Task WriteAsync(string directory, GeneratedFile file, CancellationToken cancellationToken = default);
}
