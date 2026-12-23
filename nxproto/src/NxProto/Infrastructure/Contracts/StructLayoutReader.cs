// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Reflection;
using System.Reflection.Metadata;
using System.Reflection.Metadata.Ecma335;
using System.Runtime.InteropServices;
using Microsoft.CodeAnalysis;
using NxProto.Domain.Contracts;

namespace NxProto.Infrastructure.Contracts;

/// <summary>
/// Tells how the fields of a struct without <c>[GenerateFormatter]</c> lie in memory.
/// </summary>
internal static class StructLayoutReader
{
    /// <summary>
    /// Returns the largest alignment of a field, or null when the type is no struct whose layout can be told from its fields.
    /// </summary>
    public static int? ReadPack(ITypeSymbol type, string fullName)
    {
        if (type is not { TypeKind: TypeKind.Struct, SpecialType: SpecialType.None } || !IsTransparent(fullName)
            || NalixAttributes.Find(type, "InlineArray") is not null)
        {
            return null;
        }

        (LayoutKind kind, int pack, int size) = type.DeclaringSyntaxReferences.IsEmpty ? FromMetadata(type) : FromSource(type);
        return kind != LayoutKind.Sequential || size > 0 ? null : pack > 0 ? pack : ContractType.DefaultPack;
    }

    /// <summary>Returns the name of a field, or of the property the compiler made it for.</summary>
    public static string NameOf(IFieldSymbol field)
        => field.Name.StartsWith('<') ? field.Name[1..field.Name.IndexOf('>', StringComparison.Ordinal)] : field.Name;

    // Structs of applications, and the vectors of .NET. Others of .NET hide what they consist of.
    private static bool IsTransparent(string fullName) => fullName is "System.Numerics.Vector2" or "System.Numerics.Vector3"
        or "System.Numerics.Vector4" or "System.Numerics.Quaternion" or "System.Numerics.Plane"
        || !(fullName.StartsWith("System.", StringComparison.Ordinal) || fullName.StartsWith("Nalix.", StringComparison.Ordinal));

    private static (LayoutKind Kind, int Pack, int Size) FromSource(ITypeSymbol type)
    {
        if (NalixAttributes.Find(type, "StructLayout") is not { } layout)
        {
            return (LayoutKind.Sequential, 0, 0);
        }
        int Argument(string name) => layout.NamedArguments.FirstOrDefault(a => a.Key == name).Value.Value as int? ?? 0;
        return ((LayoutKind)Convert.ToInt32(layout.ConstructorArguments[0].Value, null),
            Argument(nameof(StructLayoutAttribute.Pack)), Argument(nameof(StructLayoutAttribute.Size)));
    }

    // In an assembly, [StructLayout] is not an attribute but part of the type.
    private static (LayoutKind Kind, int Pack, int Size) FromMetadata(ITypeSymbol type)
    {
        if (type.OriginalDefinition.ContainingModule?.GetMetadata() is not { } module)
        {
            return (LayoutKind.Auto, 0, 0);
        }
        TypeDefinition definition = module.GetMetadataReader()
            .GetTypeDefinition(MetadataTokens.TypeDefinitionHandle(type.OriginalDefinition.MetadataToken & 0xFFFFFF));
        TypeLayout layout = definition.GetLayout();
        return ((definition.Attributes & TypeAttributes.LayoutMask) == TypeAttributes.SequentialLayout ? LayoutKind.Sequential : LayoutKind.Auto,
            layout.PackingSize, type.GetMembers().OfType<IFieldSymbol>().Any(f => !f.IsStatic) ? layout.Size : 0);
    }
}
