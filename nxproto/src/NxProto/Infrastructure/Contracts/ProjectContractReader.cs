// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using NxProto.Application;
using NxProto.Domain.Contracts;

namespace NxProto.Infrastructure.Contracts;

/// <summary>
/// Reads contracts from the source of a C# project.
/// </summary>
public sealed class ProjectContractReader : IContractReader
{
    /// <inheritdoc/>
    public bool CanRead(string path) => Path.GetExtension(path).Equals(".csproj", StringComparison.OrdinalIgnoreCase);

    /// <inheritdoc/>
    public async Task<IReadOnlyList<PacketContract>> ReadAsync(string path, CancellationToken cancellationToken = default)
        => File.Exists(path)
            ? Read(await new ProjectLoader().LoadAsync(path, cancellationToken).ConfigureAwait(false), cancellationToken)
            : throw new FileNotFoundException($"Could not find file '{path}'.", path);

    /// <summary>Reads the contracts of a compilation, in the order they are declared.</summary>
    /// <exception cref="InvalidOperationException">The packages of the project are missing.</exception>
    public static List<PacketContract> Read(CSharpCompilation compilation, CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(compilation);

        return SymbolContractReader.Read(
            compilation,
            compilation.SyntaxTrees.SelectMany(tree => tree.GetRoot(cancellationToken).DescendantNodes().OfType<TypeDeclarationSyntax>()
                .Select(declaration => compilation.GetSemanticModel(tree).GetDeclaredSymbol(declaration, cancellationToken)))
                .OfType<INamedTypeSymbol>(),
            "Run 'dotnet restore' on the project first.");
    }
}
