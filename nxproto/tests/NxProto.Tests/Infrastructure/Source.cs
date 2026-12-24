// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using NxProto.Application;
using NxProto.Domain.Contracts;
using NxProto.Infrastructure.Contracts;
using Xunit;

namespace NxProto.Tests.Infrastructure;

/// <summary>
/// Reads contracts that a test spells out, from their source and from the assembly it becomes.
/// </summary>
internal static class Source
{
    private const string Attributes = """
        using System;
        using System.Collections.Generic;
        using System.Runtime.InteropServices;
        using System.Threading;
        using System.Threading.Tasks;
        using Nalix.Abstractions.Networking.Packets;
        using Nalix.Abstractions.Networking.Rpc;
        using Nalix.Abstractions.Serialization;
        using Nalix.SDK.Options;
        using Nalix.SDK.Transport.Rpc;

        namespace Nalix.Abstractions.Networking.Packets
        {
            public interface IPacketStaticOpcode { static abstract ushort StaticOpCode { get; } }
            public sealed class PacketAttribute : Attribute;
            public sealed class PacketOpcodeAttribute(ushort opcode) : Attribute { public ushort Opcode => opcode; }
        }
        namespace Nalix.Abstractions.Serialization
        {
            public sealed class GenerateFormatterAttribute : Attribute;
            public sealed class SerializeOrderAttribute(int order) : Attribute { public int Order => order; }
            public sealed class SerializeHeaderAttribute(int order) : Attribute { public int Order => order; }
            public sealed class SerializeDynamicSizeAttribute(int size) : Attribute { public int Size => size; }
            public sealed class SerializeIgnoreAttribute : Attribute;
        }
        namespace Nalix.Abstractions.Networking.Rpc
        {
            public sealed class RpcServiceAttribute : Attribute;
        }
        namespace Nalix.SDK.Options
        {
            public sealed class RequestOptions;
        }
        namespace Nalix.SDK.Transport.Rpc
        {
            public readonly struct RpcCall<T>;
            public readonly struct RpcStream<T>;
        }

        """;

    private static readonly string s_runtime = Path.GetDirectoryName(typeof(object).Assembly.Location)!;

    private static readonly MetadataReference[] s_framework =
        [.. Directory.GetFiles(s_runtime, "*.dll").Select(p => MetadataReference.CreateFromFile(p))];

    /// <summary>Reads contracts from both, checks that they are the same and returns them.</summary>
    public static List<PacketContract> Read(string source, OptimizationLevel optimization = OptimizationLevel.Release)
    {
        List<PacketContract> fromProject = ReadProject(source);
        List<PacketContract> fromAssembly = ReadAssembly(source, optimization);
        Assert.Equal(fromProject.Select(Describe), fromAssembly.Select(Describe));
        return fromProject;
    }

    public static List<PacketContract> ReadProject(string source) => [.. ProjectContractReader.Read(Compile(source)).Packets];

    public static List<PacketContract> ReadAssembly(string source, OptimizationLevel optimization = OptimizationLevel.Release)
        => [.. ReadAll(source, optimization).Packets];

    /// <summary>Reads packets and services from both, checks that the services are the same and returns everything.</summary>
    public static ContractSet ReadWithServices(string source)
    {
        ContractSet set = ProjectContractReader.Read(Compile(source));
        Assert.Equal(set.Services.Select(Describe), ReadAll(source).Services.Select(Describe));
        return set;
    }

    private static ContractSet ReadAll(string source, OptimizationLevel optimization = OptimizationLevel.Release)
    {
        DirectoryInfo directory = Directory.CreateTempSubdirectory("nxproto_");
        try
        {
            string path = Path.Combine(directory.FullName, "Contracts.dll");
            CSharpCompilation compilation = Compile(source);
            Assert.True(compilation.WithOptions(compilation.Options.WithOptimizationLevel(optimization)).Emit(path).Success);
            return AssemblyContractReader.Read(path, s_runtime);
        }
        finally
        {
            directory.Delete(recursive: true);
        }
    }

    /// <summary>Returns a member of a C# type.</summary>
    public static ContractMember Member(string type, string declarations = "") => Assert.Single(
        Assert.Single(Read($"[Packet] public sealed class A {{ [SerializeOrder(0)] public {type} Value; }}\n{declarations}")).Members);

    private static string Describe(ServiceContract service) => $"{service.FullName} {service.IsGeneric} "
        + string.Join("; ", service.Methods.Select(m => $"{m.Returns} {m.Name}({string.Join(", ", m.Parameters)}) {m.IsGeneric}"));

    private static string Describe(PacketContract packet)
        => $"{packet.FullName} {packet.Opcode} " + string.Join(", ", packet.Members.Select(Describe));

    private static string Describe(ContractMember member) => $"{member.Name}:{Describe(member.Type)}#{member.Order}{member.IsHeader}{member.IsUnmanaged}";

    private static string Describe(ContractType type) => $"{type.FullName}/{type.Pack}"
        + $"<{string.Join(",", type.Arguments.Select(Describe))}>"
        + $"({string.Join(",", type.Members.Select(Describe))})[{string.Join(",", type.Memory.Select(Describe))}]";

    private static CSharpCompilation Compile(string source)
    {
        CSharpCompilation compilation = CSharpCompilation.Create(
            "Contracts",
            [CSharpSyntaxTree.ParseText(Attributes + source, new CSharpParseOptions(documentationMode: DocumentationMode.Parse))],
            s_framework,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, allowUnsafe: true));
        Assert.DoesNotContain(compilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);
        return compilation;
    }
}
