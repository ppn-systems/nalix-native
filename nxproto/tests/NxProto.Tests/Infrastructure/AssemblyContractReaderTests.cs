// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Infrastructure.Contracts;
using NxProto.Tests.Contracts;
using Xunit;

namespace NxProto.Tests.Infrastructure;

public sealed class AssemblyContractReaderTests : IDisposable
{
    private readonly DirectoryInfo _directory = Directory.CreateTempSubdirectory("nxproto_");

    public void Dispose() => _directory.Delete(recursive: true);

    [Fact]
    public async Task MissingDependencies_AreNamedAsTheCause()
    {
        string alone = Path.Combine(_directory.FullName, "Alone.dll");
        File.Copy(typeof(AllTypes).Assembly.Location, alone);

        InvalidOperationException error = await Assert.ThrowsAsync<InvalidOperationException>(() => new AssemblyContractReader().ReadAsync(alone));
        Assert.Contains("dotnet publish", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public async Task OtherFiles_AreRefused()
    {
        string text = Path.Combine(_directory.FullName, "Text.dll");
        await File.WriteAllTextAsync(text, "This is not an assembly.");

        InvalidOperationException error = await Assert.ThrowsAsync<InvalidOperationException>(() => new AssemblyContractReader().ReadAsync(text));
        Assert.Contains("not a .NET assembly", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public async Task AMissingFile_IsReported()
        => await Assert.ThrowsAsync<FileNotFoundException>(() => new AssemblyContractReader().ReadAsync(Path.Combine(_directory.FullName, "No.dll")));
}
