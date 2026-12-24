// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Microsoft.CodeAnalysis;
using NxProto.Domain.Contracts;

namespace NxProto.Infrastructure.Contracts;

/// <summary>
/// Reads the interfaces with <c>[RpcService]</c> from the types the compiler sees.
/// </summary>
internal static class SymbolServiceReader
{
    // Without type arguments, which are read on their own. Packets are found by such a name, so keywords look as they do there.
    private static readonly SymbolDisplayFormat s_name = new(
        typeQualificationStyle: SymbolDisplayTypeQualificationStyle.NameAndContainingTypesAndNamespaces,
        miscellaneousOptions: SymbolDisplayMiscellaneousOptions.ExpandNullable | SymbolDisplayMiscellaneousOptions.EscapeKeywordIdentifiers);

    /// <summary>Returns the contracts of the services among <paramref name="types"/>. One without methods has nothing to call.</summary>
    /// <param name="types">The types to look at. Some may occur several times.</param>
    /// <param name="advice">What to do when types cannot be found.</param>
    public static List<ServiceContract> Read(IEnumerable<INamedTypeSymbol> types, string advice) =>
    [
        .. types.Where(t => t.TypeKind == TypeKind.Interface && NalixAttributes.Find(t, NalixAttributes.RpcService) is not null)
            .Distinct<INamedTypeSymbol>(SymbolEqualityComparer.Default)
            .Select(type => new ServiceContract(type.Name, type.ToDisplayString(), ReadMethods(type, advice))
            {
                IsGeneric = type.IsGenericType,
                Summary = Documentation.Summarize(type)
            })
            .Where(service => service.Methods.Count > 0)
    ];

    private static List<ServiceMethod> ReadMethods(INamedTypeSymbol service, string advice)
    {
        List<ServiceMethod> methods =
        [
            .. service.AllInterfaces.Prepend(service).SelectMany(SymbolContractReader.InOrder).OfType<IMethodSymbol>()
                .Where(m => m is { MethodKind: MethodKind.Ordinary, IsStatic: false })
                .Select(m => new ServiceMethod(m.Name, Mention(m.ReturnType), [.. m.Parameters.Select(p => Mention(p.Type))])
                {
                    IsGeneric = m.IsGenericMethod,
                    Summary = Documentation.Summarize(m)
                })
        ];

        // An interface may repeat a method of one it extends.
        return [.. methods.DistinctBy(m => $"{m.Name}({string.Join(", ", m.Parameters)})")];

        ContractType Mention(ITypeSymbol type) => type.TypeKind == TypeKind.Error
            ? throw new InvalidOperationException($"'{service.ToDisplayString()}' uses types that cannot be found. {advice}")
            : new ContractType(type.ToDisplayString(s_name), type is INamedTypeSymbol named ? [.. named.TypeArguments.Select(Mention)] : []);
    }
}
