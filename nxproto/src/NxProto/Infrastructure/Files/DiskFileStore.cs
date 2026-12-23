// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;

namespace NxProto.Infrastructure.Files;

/// <summary>
/// Writes generated files to disk.
/// </summary>
public sealed class DiskFileStore : IFileStore
{
    /// <inheritdoc/>
    public async Task WriteAsync(string directory, GeneratedFile file, CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(file);

        string path = Path.GetFullPath(Path.Combine(directory, file.Path));
        _ = Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        await File.WriteAllTextAsync(path, file.Content, cancellationToken).ConfigureAwait(false);
    }
}
