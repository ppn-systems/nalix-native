// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Reflection.Metadata;
using System.Reflection.Metadata.Ecma335;
using System.Reflection.PortableExecutable;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace NxProto.Infrastructure.Contracts;

/// <summary>
/// Finds the opcode of a packet class: what it implements <c>IPacketStaticOpcode</c> with, which is what Nalix sends. A class
/// without that interface has it in <c>[PacketOpcode]</c>, or else in a static member with a well-known name.
/// </summary>
internal static class OpcodeReader
{
    private const string Interface = "IPacketStaticOpcode";

    // The first one found counts.
    private static readonly string[] s_memberNames = ["StaticOpCode", "OpCode", "OpCodeValue", "OPCODE"];

    /// <summary>Returns the opcode, or 0 when the class declares none.</summary>
    /// <exception cref="InvalidOperationException">It cannot be found, or its value is only known when the program runs.</exception>
    public static ushort Read(INamedTypeSymbol type, Compilation compilation)
    {
        if (type.AllInterfaces.FirstOrDefault(i => i.Name == Interface) is { } contract)
        {
            return contract.GetMembers(s_memberNames[0]).Select(type.FindImplementationForInterfaceMember).FirstOrDefault() is { } implementation
                ? ReadMember(implementation, compilation)
                : throw new InvalidOperationException($"The opcode of '{type.ToDisplayString()}' cannot be found: it does not implement {Interface}.{s_memberNames[0]}.");
        }
        if (ToOpcode(NalixAttributes.Find(type, NalixAttributes.PacketOpcode)?.ConstructorArguments.FirstOrDefault().Value) is { } opcode)
        {
            return opcode;
        }

        ISymbol? member = s_memberNames.SelectMany(name => type.GetMembers(name)).FirstOrDefault(m => m is IFieldSymbol or IPropertySymbol && m.IsStatic);
        return member is null ? (ushort)0 : ReadMember(member, compilation);
    }

    private static ushort ReadMember(ISymbol member, Compilation compilation)
        => ToOpcode(ReadConstant(member.OriginalDefinition, compilation)) ?? throw new InvalidOperationException(
            $"The opcode '{member.ToDisplayString()}' is not a constant between 0 and {ushort.MaxValue}.");

    private static ushort? ToOpcode(object? value)
        => value is byte or sbyte or ushort or short or uint or int or ulong or long
            && Convert.ToDecimal(value, null) is >= 0 and <= ushort.MaxValue and var number
            ? (ushort)number
            : null;

    /// <summary>Returns the value of a constant, or of a static member that always has the same one.</summary>
    private static object? ReadConstant(ISymbol member, Compilation compilation) => member switch
    {
        IFieldSymbol { IsConst: true } field => field.ConstantValue,
        { DeclaringSyntaxReferences.IsEmpty: true } => ReadCompiled(member, compilation),
        _ => member.DeclaringSyntaxReferences.Select(r => FindValue(r.GetSyntax())).OfType<ExpressionSyntax>()
            .Select(e => FindDeclaring(member, compilation).GetSemanticModel(e.SyntaxTree).GetConstantValue(e).Value).FirstOrDefault()
    };

    // A base class can come from the source of another project.
    private static Compilation FindDeclaring(ISymbol member, Compilation compilation)
        => compilation.GetMetadataReference(member.ContainingAssembly) is CompilationReference project ? project.Compilation : compilation;

    private static ExpressionSyntax? FindValue(SyntaxNode declaration)
    {
        if (declaration is not PropertyDeclarationSyntax property)
        {
            return (declaration as VariableDeclaratorSyntax)?.Initializer?.Value;
        }
        AccessorDeclarationSyntax? getter = property.AccessorList?.Accessors.FirstOrDefault(a => a.IsKind(SyntaxKind.GetAccessorDeclaration));
        return property.ExpressionBody?.Expression
            ?? property.Initializer?.Value
            ?? getter?.ExpressionBody?.Expression
            ?? getter?.Body?.Statements.OfType<ReturnStatementSyntax>().FirstOrDefault()?.Expression;
    }

    private static object? ReadCompiled(ISymbol member, Compilation compilation)
    {
        if (compilation.GetMetadataReference(member.ContainingAssembly) is not PortableExecutableReference { FilePath: { } path })
        {
            return null;
        }

        using PEReader assembly = new(File.OpenRead(path));
        if (member is IPropertySymbol { GetMethod: { } getter })
        {
            (long? returned, int field) = ConstantCode.Run(ReadCode(assembly, getter));
            return returned ?? ReadInitial(assembly, member.ContainingType, field);
        }
        return ReadInitial(assembly, member.ContainingType, member.MetadataToken);
    }

    private static long? ReadInitial(PEReader assembly, INamedTypeSymbol type, int field)
        => type.StaticConstructors.FirstOrDefault() is { } initializer
            ? ConstantCode.FindStored(ReadCode(assembly, initializer), field)
            : null;

    private static BlobReader ReadCode(PEReader assembly, IMethodSymbol method)
    {
        MethodDefinition definition = assembly.GetMetadataReader()
            .GetMethodDefinition(MetadataTokens.MethodDefinitionHandle(method.MetadataToken & 0xFFFFFF));
        return assembly.GetMethodBody(definition.RelativeVirtualAddress).GetILReader();
    }
}
