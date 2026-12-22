// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.MSBuild;
using NxProto.Application;
using NxProto.Domain.Contracts;

namespace NxProto.Infrastructure.Contracts;

/// <summary>
/// Reads contracts from the source of a C# project.
/// </summary>
/// <param name="warn">Receives what MSBuild complains about while it loads the project.</param>
public sealed class ProjectContractReader(Action<string> warn) : IContractReader
{
    /// <inheritdoc/>
    public bool CanRead(string path) => Path.GetExtension(path).Equals(".csproj", StringComparison.OrdinalIgnoreCase);

    /// <inheritdoc/>
    public async Task<IReadOnlyList<PacketContract>> ReadAsync(string path, CancellationToken cancellationToken = default)
    {
        using MSBuildWorkspace workspace = MSBuildWorkspace.Create();
        _ = workspace.RegisterWorkspaceFailedHandler(e => warn(e.Diagnostic.Message));

        Project project = await workspace.OpenProjectAsync(path, cancellationToken: cancellationToken).ConfigureAwait(false);
        Compilation compilation = await project.GetCompilationAsync(cancellationToken).ConfigureAwait(false)
            ?? throw new InvalidOperationException($"'{path}' cannot be compiled.");

        return Read(compilation, cancellationToken);
    }

    /// <summary>Reads the contracts of a compilation.</summary>
    /// <exception cref="InvalidOperationException">The packages of the project are missing.</exception>
    public static List<PacketContract> Read(Compilation compilation, CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(compilation);

        List<PacketContract> contracts = [];
        HashSet<INamedTypeSymbol> seen = new(SymbolEqualityComparer.Default); // a partial class has several declarations
        foreach (SyntaxTree tree in compilation.SyntaxTrees)
        {
            SemanticModel model = compilation.GetSemanticModel(tree);
            foreach (TypeDeclarationSyntax declaration in tree.GetRoot(cancellationToken).DescendantNodes().OfType<TypeDeclarationSyntax>())
            {
                if (model.GetDeclaredSymbol(declaration, cancellationToken) is INamedTypeSymbol symbol && IsPacket(symbol) && seen.Add(symbol))
                {
                    // Without the types of Nalix, attributes have no arguments and every member would seem to have order 0.
                    if (FindAttribute(symbol, NalixAttributes.Packet)!.AttributeClass!.TypeKind == TypeKind.Error)
                    {
                        throw new InvalidOperationException(
                            $"'{symbol.ToDisplayString()}' uses types that cannot be found. Run 'dotnet restore' on the project first.");
                    }
                    contracts.Add(new PacketContract(
                        symbol.Name, symbol.ToDisplayString(), ReadOpcode(symbol, compilation), [.. ReadMembers(symbol)]));
                }
            }
        }

        return contracts;
    }

    private static ContractType Describe(ITypeSymbol type)
    {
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
        && FindAttribute(symbol, NalixAttributes.Packet) is not null;

    private static ushort ReadOpcode(INamedTypeSymbol symbol, Compilation compilation)
    {
        object? attribute = FindAttribute(symbol, NalixAttributes.PacketOpcode)?.ConstructorArguments.FirstOrDefault().Value;
        return OpcodeConvention.Choose(OpcodeConvention.MemberNames
            .SelectMany(name => symbol.GetMembers(name))
            .Select(member => ReadConstant(member, compilation))
            .Prepend(attribute));
    }

    /// <summary>Returns the value of a constant, or of a static property that always returns the same one.</summary>
    private static object? ReadConstant(ISymbol member, Compilation compilation) => member switch
    {
        IFieldSymbol { IsConst: true } field => field.ConstantValue,
        IPropertySymbol { IsStatic: true } property => property.DeclaringSyntaxReferences
            .Select(r => r.GetSyntax()).OfType<PropertyDeclarationSyntax>()
            .Select(FindReturnedExpression).OfType<ExpressionSyntax>()
            .Select(e => compilation.GetSemanticModel(e.SyntaxTree).GetConstantValue(e).Value)
            .FirstOrDefault(),
        _ => null
    };

    private static ExpressionSyntax? FindReturnedExpression(PropertyDeclarationSyntax property)
    {
        AccessorDeclarationSyntax? getter = property.AccessorList?.Accessors.FirstOrDefault(a => a.Keyword.ValueText == "get");
        return property.ExpressionBody?.Expression
            ?? property.Initializer?.Value
            ?? getter?.ExpressionBody?.Expression
            ?? getter?.Body?.Statements.OfType<ReturnStatementSyntax>().FirstOrDefault()?.Expression;
    }

    private static IEnumerable<ContractMember> ReadMembers(INamedTypeSymbol symbol)
    {
        for (INamedTypeSymbol? current = symbol; current is { SpecialType: SpecialType.None }; current = current.BaseType)
        {
            foreach (ISymbol member in current.GetMembers())
            {
                ITypeSymbol? type = member switch
                {
                    IFieldSymbol field => field.Type,
                    IPropertySymbol property => property.Type,
                    _ => null
                };
                if (type is null || member.IsStatic || FindAttribute(member, NalixAttributes.SerializeIgnore) is not null)
                {
                    continue;
                }

                AttributeData? header = FindAttribute(member, NalixAttributes.SerializeHeader);
                if ((header ?? FindAttribute(member, NalixAttributes.SerializeOrder)) is { } attribute)
                {
                    int order = attribute.ConstructorArguments is [{ Value: int value }, ..] ? value : 0;
                    yield return new ContractMember(member.Name, Describe(type), order, header is not null);
                }
            }
        }
    }

    private static AttributeData? FindAttribute(ISymbol member, string attribute)
        => member.GetAttributes().FirstOrDefault(a => NalixAttributes.Is(a.AttributeClass?.Name, attribute));
}
