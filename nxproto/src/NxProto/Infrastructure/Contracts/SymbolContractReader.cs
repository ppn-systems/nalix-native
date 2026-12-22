// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using NxProto.Domain.Contracts;

namespace NxProto.Infrastructure.Contracts;

/// <summary>
/// Reads contracts from the types the compiler sees, whether they come from source or from an assembly.
/// </summary>
internal static class SymbolContractReader
{
    /// <summary>Returns the contracts of the packets among <paramref name="types"/>.</summary>
    /// <param name="compilation">Where the types come from.</param>
    /// <param name="types">The types to look at. Some may occur several times.</param>
    /// <param name="advice">What to do when types cannot be found.</param>
    public static List<PacketContract> Read(Compilation compilation, IEnumerable<INamedTypeSymbol> types, string advice)
    {
        List<PacketContract> contracts = [];
        foreach (INamedTypeSymbol type in types.Where(IsPacket).Distinct<INamedTypeSymbol>(SymbolEqualityComparer.Default))
        {
            // Without the types of Nalix, attributes have no arguments and every member would seem to have order 0.
            if (NalixAttributes.Find(type, NalixAttributes.Packet)!.AttributeClass!.TypeKind == TypeKind.Error)
            {
                throw new InvalidOperationException($"'{type.ToDisplayString()}' uses types that cannot be found. {advice}");
            }
            contracts.Add(new PacketContract(
                type.Name, type.ToDisplayString(), OpcodeReader.Read(type, compilation), ReadMembers(type, [type])));
        }
        return contracts;
    }

    /// <summary>Describes a type as contracts mention it.</summary>
    public static ContractType Describe(ITypeSymbol type) => Describe(type, []);

    private static bool IsPacket(INamedTypeSymbol type) => type is { IsAbstract: false, IsGenericType: false, TypeKind: not TypeKind.Interface }
        && NalixAttributes.Find(type, NalixAttributes.Packet) is not null;

    /// <param name="type">The type to describe.</param>
    /// <param name="outer">The types that contain it: inside itself, a type gets no members.</param>
    private static ContractType Describe(ITypeSymbol type, ImmutableStack<ITypeSymbol> outer)
    {
        switch (type)
        {
            case INamedTypeSymbol { EnumUnderlyingType: { } underlying }:
                return Describe(underlying, outer);
            case IArrayTypeSymbol { IsSZArray: true } array:
                return new ContractType(ContractType.Array, Describe(array.ElementType, outer));
            default:
                string name = type.Name.Length > 0 ? type.Name : type.ToDisplayString();
                string fullName = type.ContainingNamespace is { IsGlobalNamespace: false } ns ? $"{ns.ToDisplayString()}.{name}" : name;
                ContractType description = new(
                    fullName, type is INamedTypeSymbol named ? [.. named.TypeArguments.Select(a => Describe(a, outer))] : []);
                return outer.Contains(type, SymbolEqualityComparer.Default) ? description : AddParts(description, type, outer.Push(type));
        }
    }

    private static ContractType AddParts(ContractType description, ITypeSymbol type, ImmutableStack<ITypeSymbol> outer)
    {
        if (!type.IsAbstract && NalixAttributes.Find(type, NalixAttributes.GenerateFormatter) is not null)
        {
            return description with { Members = ReadMembers(type, outer) };
        }
        return StructLayoutReader.ReadPack(type, description.FullName) is { } pack
            ? description with
            {
                Memory = [.. InOrder(type).OfType<IFieldSymbol>().Where(f => !f.IsStatic).Select(f => new ContractMember(
                    StructLayoutReader.NameOf(f), Describe(f.Type, outer), ContractMember.Unordered, IsHeader: false))],
                Pack = pack
            }
            : description;
    }

    private static List<ContractMember> ReadMembers(ITypeSymbol type, ImmutableStack<ITypeSymbol> outer)
    {
        List<IReadOnlyList<DeclaredMember>> levels = [];
        List<IReadOnlyList<DeclaredMember>> compiled = [];
        for (ITypeSymbol? current = type; current is { SpecialType: SpecialType.None }; current = current.BaseType)
        {
            levels.Add([.. InOrder(current)
                .Where(m => !m.IsStatic && m is IFieldSymbol or IPropertySymbol { IsIndexer: false }).Select(m => Declare(m, outer))]);
            if (current.DeclaringSyntaxReferences.IsEmpty)
            {
                compiled.Add(levels[^1]);
            }
        }

        List<ContractMember> members = MemberSelection.Select(levels);
        foreach (IReadOnlyList<DeclaredMember> level in compiled)
        {
            if (level.Where(m => members.Exists(s => s.Name == m.Name && s.Order == ContractMember.Unordered))
                .Select(m => m.IsProperty).Distinct().Count() > 1)
            {
                throw new InvalidOperationException($"'{type.ToDisplayString()}' has fields and properties without [SerializeOrder]. "
                    + "An assembly does not tell in which order they were declared: read the project instead.");
            }
        }
        return members;
    }

    // Source keeps the order of declaration. So do the tokens of an assembly, but only among fields and among properties.
    private static IEnumerable<ISymbol> InOrder(ITypeSymbol type)
        => type.DeclaringSyntaxReferences.IsEmpty ? type.GetMembers().OrderBy(m => m.MetadataToken) : type.GetMembers();

    private static DeclaredMember Declare(ISymbol member, ImmutableStack<ITypeSymbol> outer)
    {
        return new DeclaredMember(member.Name, () => Describe(TypeOf(member), outer))
        {
            IsUnmanaged = TypeOf(member.OriginalDefinition).IsUnmanagedType, // in a generic class, a T is not
            IsProperty = member is IPropertySymbol,
            IsOverride = member.IsOverride,
            IsVisible = member is { IsImplicitlyDeclared: false, DeclaredAccessibility: Accessibility.Public or Accessibility.Internal },
            IsIgnored = NalixAttributes.Find(member, NalixAttributes.SerializeIgnore) is not null,
            HasSizeHint = NalixAttributes.Find(member, NalixAttributes.SerializeDynamicSize) is not null,
            HeaderOrder = NalixAttributes.FindOrder(member, NalixAttributes.SerializeHeader),
            Order = NalixAttributes.FindOrder(member, NalixAttributes.SerializeOrder)
        };
    }

    private static ITypeSymbol TypeOf(ISymbol member) => member is IPropertySymbol property ? property.Type : ((IFieldSymbol)member).Type;
}
