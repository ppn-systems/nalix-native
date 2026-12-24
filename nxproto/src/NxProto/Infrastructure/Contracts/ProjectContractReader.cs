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
    public async Task<ContractSet> ReadAsync(string path, CancellationToken cancellationToken = default)
    {
        if (!File.Exists(path))
        {
            throw new FileNotFoundException($"Could not find file '{path}'.", path);
        }

        ProjectLoader loader = new();
        CSharpCompilation compilation = await loader.LoadAsync(path, cancellationToken).ConfigureAwait(false);
        return Read(compilation, cancellationToken) with
        {
            OtherProjects = [.. loader.Loaded
                .Where(p => p.Compilation != compilation && TypesIn(p.Compilation, cancellationToken).Any(SymbolContractReader.IsPacket))
                .Select(p => p.Path)]
        };
    }

    /// <summary>Reads the contracts of a compilation, in the order they are declared.</summary>
    /// <exception cref="InvalidOperationException">The packages of the project are missing.</exception>
    public static ContractSet Read(CSharpCompilation compilation, CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(compilation);

        const string Advice = "Run 'dotnet restore' on the project first.";
        INamedTypeSymbol[] types = [.. TypesIn(compilation, cancellationToken)];
        return new ContractSet(SymbolContractReader.Read(compilation, types, Advice), SymbolServiceReader.Read(types, Advice));
    }

    private static IEnumerable<INamedTypeSymbol> TypesIn(CSharpCompilation compilation, CancellationToken cancellationToken)
        => compilation.SyntaxTrees.SelectMany(tree => tree.GetRoot(cancellationToken).DescendantNodes().OfType<TypeDeclarationSyntax>()
            .Select(declaration => compilation.GetSemanticModel(tree).GetDeclaredSymbol(declaration, cancellationToken)))
            .OfType<INamedTypeSymbol>();
}
