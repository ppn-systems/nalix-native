// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.MSBuild;
using NXProto.Core.Constants;
using NXProto.Core.Contracts;
using NXProto.Core.Models;

namespace NXProto.Engine.Analysis;

/// <summary>
/// Reads packet contracts from the source of a C# project.
/// </summary>
public sealed class RoslynProjectAnalyzer : IContractAnalyzer
{
    /// <inheritdoc/>
    public async Task<IReadOnlyList<PacketSchema>> AnalyzeAsync(string targetPath, CancellationToken ct = default)
    {
        ArgumentNullException.ThrowIfNull(targetPath);

        using MSBuildWorkspace workspace = MSBuildWorkspace.Create();
        _ = workspace.RegisterWorkspaceFailedHandler(e => Console.WriteLine($"[WARN] MSBuild: {e.Diagnostic.Message}"));

        Project project = await workspace.OpenProjectAsync(targetPath, cancellationToken: ct).ConfigureAwait(false);
        Compilation compilation = await project.GetCompilationAsync(ct).ConfigureAwait(false)
            ?? throw new InvalidOperationException($"Cannot obtain compilation from project: {targetPath}");

        return Analyze(compilation, ct);
    }

    /// <summary>Reads the packet contracts of a compilation.</summary>
    public static List<PacketSchema> Analyze(Compilation compilation, CancellationToken ct = default)
    {
        ArgumentNullException.ThrowIfNull(compilation);

        PacketSchemaBuilder builder = new();
        HashSet<INamedTypeSymbol> seen = new(SymbolEqualityComparer.Default); // a partial class has several declarations
        foreach (SyntaxTree tree in compilation.SyntaxTrees)
        {
            SemanticModel model = compilation.GetSemanticModel(tree);
            foreach (TypeDeclarationSyntax declaration in tree.GetRoot(ct).DescendantNodes().OfType<TypeDeclarationSyntax>())
            {
                if (model.GetDeclaredSymbol(declaration, ct) is INamedTypeSymbol symbol && IsPacket(symbol) && seen.Add(symbol))
                {
                    builder.Add(symbol.Name, symbol.ToDisplayString(), OpCodeEvaluator.Evaluate(symbol, model), ReadMembers(symbol));
                }
            }
        }

        return builder.Build();
    }

    /// <summary>Describes a type symbol.</summary>
    public static ContractType Describe(ITypeSymbol type)
    {
        ArgumentNullException.ThrowIfNull(type);

        switch (type)
        {
            case INamedTypeSymbol { EnumUnderlyingType: { } underlying }:
                return Describe(underlying);
            case IArrayTypeSymbol { IsSZArray: true } array:
                return new ContractType(ContractType.Array, Describe(array.ElementType));
            default:
                string name = type.Name.Length > 0 ? type.Name : type.ToDisplayString();
                string fullName = type.ContainingNamespace is { IsGlobalNamespace: false } ns ? $"{ns.ToDisplayString()}.{name}" : name;
                return new ContractType(fullName, type is INamedTypeSymbol named ? [.. named.TypeArguments.Select(Describe)] : []);
        }
    }

    private static bool IsPacket(INamedTypeSymbol symbol) => !symbol.IsAbstract && !symbol.IsGenericType
        && symbol.GetAttributes().Any(a => a.AttributeClass?.Name is "PacketAttribute" or "Packet");

    private static IEnumerable<ContractMember> ReadMembers(INamedTypeSymbol symbol)
    {
        for (INamedTypeSymbol? current = symbol; current is { SpecialType: SpecialType.None }; current = current.BaseType)
        {
            foreach (ISymbol member in current.GetMembers())
            {
                ITypeSymbol? type = member switch
                {
                    IFieldSymbol f => f.Type,
                    IPropertySymbol p => p.Type,
                    _ => null
                };
                if (type is null || member.IsStatic || Find(member, ContractMetadata.SerializeIgnoreAttribute) is not null)
                {
                    continue;
                }

                AttributeData? header = Find(member, ContractMetadata.SerializeHeaderAttribute);
                if ((header ?? Find(member, ContractMetadata.SerializeOrderAttribute)) is { } attribute)
                {
                    int order = attribute.ConstructorArguments is [{ Value: int value }, ..] ? value : 0;
                    yield return new ContractMember(member.Name, Describe(type), order, header is not null);
                }
            }
        }
    }

    private static AttributeData? Find(ISymbol member, string attribute)
        => member.GetAttributes().FirstOrDefault(a => a.AttributeClass?.ToDisplayString() == attribute);
}
