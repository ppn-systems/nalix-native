// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Application;

/// <summary>
/// Keeps generated files.
/// </summary>
public interface IFileStore
{
    /// <summary>Returns the text of a file below <paramref name="directory"/>, or null when there is none.</summary>
    Task<string?> ReadAsync(string directory, string path, CancellationToken cancellationToken = default);

    /// <summary>
    /// Writes a file below <paramref name="directory"/>, replacing one that exists. One with the same text is not touched.
    /// </summary>
    Task WriteAsync(string directory, GeneratedFile file, CancellationToken cancellationToken = default);
}
