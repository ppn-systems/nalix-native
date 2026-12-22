// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Runtime.CompilerServices;
using Xunit;

namespace NxProto.Tests;

/// <summary>
/// The folders of the project are its layers. This keeps dependencies pointing inwards.
/// </summary>
public sealed class ArchitectureTests
{
    private const string Roslyn = "Microsoft.CodeAnalysis";

    [Theory]
    [InlineData("Domain", "NxProto.Application", "NxProto.Infrastructure", "NxProto.CommandLine", Roslyn, "System.IO", "System.Reflection")]
    [InlineData("Application", "NxProto.Infrastructure", "NxProto.CommandLine", Roslyn, "System.Reflection")]
    [InlineData("Infrastructure", "NxProto.CommandLine")]
    [InlineData("Infrastructure/Generators", "NxProto.Domain.Contracts", "NxProto.Infrastructure.Contracts", Roslyn)]
    public void Layer_DoesNotUse(string layer, params string[] forbidden)
    {
        string[] files = Directory.GetFiles(Path.Combine(SourceDirectory(), layer), "*.cs", SearchOption.AllDirectories);

        Assert.NotEmpty(files);
        Assert.All(files, file => Assert.All(forbidden, name => Assert.DoesNotContain(name, File.ReadAllText(file), StringComparison.Ordinal)));
    }

    [Fact]
    public void Namespaces_AreThoseOfTheirFolders()
    {
        string root = SourceDirectory();
        Assert.All(["Domain", "Application", "Infrastructure", "CommandLine"], layer =>
            Assert.All(Directory.GetFiles(Path.Combine(root, layer), "*.cs", SearchOption.AllDirectories), file =>
            {
                string folder = Path.GetRelativePath(root, Path.GetDirectoryName(file)!).Replace(Path.DirectorySeparatorChar, '.');
                Assert.Contains($"namespace NxProto.{folder};", File.ReadAllText(file), StringComparison.Ordinal);
            }));
    }

    private static string SourceDirectory([CallerFilePath] string path = "")
        => Path.GetFullPath(Path.Combine(Path.GetDirectoryName(path)!, "..", "..", "src", "NxProto"));
}
