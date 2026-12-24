// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using NxProto.Application;
using NxProto.Domain.Contracts;

namespace NxProto.Infrastructure.Contracts;

/// <summary>
/// Reads contracts from a compiled assembly without running it. Its dependencies must be next to it.
/// </summary>
public sealed class AssemblyContractReader : IContractReader
{
    /// <inheritdoc/>
    public bool CanRead(string path) => Path.GetExtension(path).Equals(".dll", StringComparison.OrdinalIgnoreCase);

    /// <inheritdoc/>
    public async Task<ContractSet> ReadAsync(string path, CancellationToken cancellationToken = default)
    {
        string runtime = await DotnetCommand.FindRuntimeAsync(cancellationToken).ConfigureAwait(false);
        return Read(path, runtime);
    }

    /// <summary>Reads the contracts of an assembly.</summary>
    /// <param name="path">Path of the assembly.</param>
    /// <param name="runtime">Folder with the assemblies of .NET.</param>
    /// <exception cref="InvalidOperationException">Assemblies it depends on are missing.</exception>
    public static ContractSet Read(string path, string runtime)
    {
        ArgumentNullException.ThrowIfNull(path);

        path = Path.GetFullPath(path);
        PortableExecutableReference assembly = CreateReference(path);
        IEnumerable<string> dependencies = Directory.EnumerateFiles(Path.GetDirectoryName(path)!, "*.dll")
            .Where(file => file != path)
            .Concat(Directory.EnumerateFiles(runtime, "*.dll"))
            .DistinctBy(Path.GetFileName, StringComparer.OrdinalIgnoreCase);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "Contracts",
            references: [assembly, .. dependencies.Select(CreateReference)],
            options: new CSharpCompilationOptions(
                OutputKind.DynamicallyLinkedLibrary, metadataImportOptions: MetadataImportOptions.All));

        if (compilation.GetAssemblyOrModuleSymbol(assembly) is not IAssemblySymbol symbol)
        {
            throw new InvalidOperationException($"'{path}' is not a .NET assembly.");
        }
        const string Advice = "Put the assemblies it depends on next to it with 'dotnet publish', or read the project instead.";
        INamedTypeSymbol[] types = [.. TypesIn(symbol.GlobalNamespace).OrderBy(type => type.MetadataToken)];
        return new ContractSet(SymbolContractReader.Read(compilation, types, Advice), SymbolServiceReader.Read(types, Advice));
    }

    private static PortableExecutableReference CreateReference(string path)
        => MetadataReference.CreateFromFile(path, documentation: new DocumentationFile(Path.ChangeExtension(path, ".xml")));

    private static IEnumerable<INamedTypeSymbol> TypesIn(INamespaceOrTypeSymbol container) => container.GetMembers()
        .OfType<INamespaceOrTypeSymbol>()
        .SelectMany(member => member is INamedTypeSymbol type ? TypesIn(type).Prepend(type) : TypesIn(member));
}
