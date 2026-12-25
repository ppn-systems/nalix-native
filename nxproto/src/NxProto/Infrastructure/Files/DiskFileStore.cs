// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;

namespace NxProto.Infrastructure.Files;

/// <summary>
/// Keeps generated files on disk.
/// </summary>
public sealed class DiskFileStore : IFileStore
{
    /// <inheritdoc/>
    public async Task<string?> ReadAsync(string directory, string path, CancellationToken cancellationToken = default)
    {
        string file = Path.Combine(directory, path);
        return File.Exists(file) ? await File.ReadAllTextAsync(file, cancellationToken).ConfigureAwait(false) : null;
    }

    /// <inheritdoc/>
    public async Task WriteAsync(string directory, GeneratedFile file, CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(file);

        if (await this.ReadAsync(directory, file.Path, cancellationToken).ConfigureAwait(false) == file.Content)
        {
            return;
        }
        string path = Path.GetFullPath(Path.Combine(directory, file.Path));
        _ = Directory.CreateDirectory(Path.GetDirectoryName(path)!);
        await File.WriteAllTextAsync(path, file.Content, cancellationToken).ConfigureAwait(false);
    }
}
