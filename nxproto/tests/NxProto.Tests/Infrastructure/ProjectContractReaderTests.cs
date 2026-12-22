// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using NxProto.Domain.Contracts;
using NxProto.Infrastructure.Contracts;
using Xunit;

namespace NxProto.Tests.Infrastructure;

public sealed class ProjectContractReaderTests
{
    private const string Attributes = """
        using System;
        using System.Collections.Generic;
        using Nalix.Abstractions.Networking.Packets;
        using Nalix.Abstractions.Serialization;

        namespace Nalix.Abstractions.Networking.Packets { public sealed class PacketAttribute : Attribute; }
        namespace Nalix.Abstractions.Serialization
        {
            public sealed class SerializeOrderAttribute(int order) : Attribute { public int Order => order; }
            public sealed class SerializeHeaderAttribute(int order) : Attribute { public int Order => order; }
            public sealed class SerializeIgnoreAttribute : Attribute;
        }

        """;

    [Fact]
    public void Members_AreThoseWithAnOrder()
    {
        PacketContract packet = Assert.Single(Read("""
            public abstract class Base { [SerializeHeader(0)] public int Id { get; set; } }

            [Packet] public sealed class Chat : Base
            {
                public const ushort OpCode = 0x0102;
                [SerializeOrder(1)] public string Text { get; set; }
                [SerializeOrder(0)] private long? _room;
                [SerializeOrder(2), SerializeIgnore] public object Local { get; set; }
                public object Unmarked { get; set; }
            }
            """));

        Assert.Equal("Chat", packet.Name);
        Assert.Equal(0x0102, packet.Opcode);
        Assert.Equal(
        [
            new ContractMember("Id", new ContractType("System.Int32"), 0, true),
            new ContractMember("Text", new ContractType("System.String"), 1, false)
        ], packet.Members.Where(m => m.Name != "_room").OrderBy(m => m.Name));
        Assert.Equal("System.Nullable<System.Int64>", packet.Members.Single(m => m.Name == "_room").Type.ToString());
    }

    [Fact]
    public void PartialClasses_AreReadOnce()
        => Assert.Single(Read("[Packet] public partial class A; public partial class A { [SerializeOrder(0)] public int X; }"));

    [Theory]
    [InlineData("public const ushort OpCode = 0x10;", 0x10)]
    [InlineData("public static ushort StaticOpCode => 0x11;", 0x11)]
    [InlineData("public static ushort StaticOpCode { get; } = 0x12;", 0x12)]
    [InlineData("public static ushort StaticOpCode { get { return 0x13; } }", 0x13)]
    [InlineData("public const ushort OPCODE = 1; public static ushort StaticOpCode => 0x14;", 0x14)]
    [InlineData("public int OpCode => 5;", 0)]
    [InlineData("", 0)]
    public void Opcode_IsThatOfAStaticMember(string member, int expected)
        => Assert.Equal(expected, Assert.Single(Read($"[Packet] public sealed class A {{ {member} }}")).Opcode);

    [Fact]
    public void MissingPackages_AreNamedAsTheCause()
    {
        CSharpCompilation compilation = CSharpCompilation.Create(
            "Contracts", [CSharpSyntaxTree.ParseText("[Packet] public class A { [SerializeOrder(0)] public int X; [SerializeOrder(1)] public int Y; }")]);

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() => ProjectContractReader.Read(compilation));
        Assert.Contains("dotnet restore", error.Message, StringComparison.Ordinal);
    }

    private static List<PacketContract> Read(string source)
    {
        CSharpCompilation compilation = CSharpCompilation.Create(
            "Contracts",
            [CSharpSyntaxTree.ParseText(Attributes + source)],
            [.. ((string)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES")!).Split(Path.PathSeparator)
                .Select(p => MetadataReference.CreateFromFile(p))],
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        Assert.DoesNotContain(compilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);
        return ProjectContractReader.Read(compilation);
    }
}
