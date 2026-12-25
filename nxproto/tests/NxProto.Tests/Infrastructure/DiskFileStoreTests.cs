// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;
using NxProto.Infrastructure.Files;
using Xunit;

namespace NxProto.Tests.Infrastructure;

public sealed class DiskFileStoreTests : IDisposable
{
    private readonly string _directory = Directory.CreateTempSubdirectory("nxproto_").FullName;

    public void Dispose() => Directory.Delete(_directory, recursive: true);

    [Fact]
    public async Task Write_TouchesOnlyFilesThatChange()
    {
        DiskFileStore store = new();
        string path = Path.Combine(_directory, "src", "a.txt");
        DateTime before = new(2020, 1, 1, 0, 0, 0, DateTimeKind.Utc);

        Assert.Null(await store.ReadAsync(_directory, "src/a.txt"));
        await store.WriteAsync(_directory, new GeneratedFile("src/a.txt", "one\n"));
        Assert.Equal("one\n", await store.ReadAsync(_directory, "src/a.txt"));

        File.SetLastWriteTimeUtc(path, before);
        await store.WriteAsync(_directory, new GeneratedFile("src/a.txt", "one\n"));
        Assert.Equal(before, File.GetLastWriteTimeUtc(path));

        await store.WriteAsync(_directory, new GeneratedFile("src/a.txt", "two\n"));
        Assert.NotEqual(before, File.GetLastWriteTimeUtc(path));
        Assert.Equal("two\n", await File.ReadAllTextAsync(path));
    }
}
