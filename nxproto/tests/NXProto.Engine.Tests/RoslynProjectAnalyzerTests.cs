// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using NXProto.Core.Models;
using NXProto.Engine.Analysis;
using Xunit;

namespace NXProto.Engine.Tests;

public sealed class RoslynProjectAnalyzerTests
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
    public void Members_AreOrderedAndNamed()
    {
        PacketSchema packet = Assert.Single(Analyze("""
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
        Assert.Equal(0x0102, packet.OpCode);
        Assert.Equal(["Header", "Id", "Room", "Text"], packet.Fields.Select(f => f.Name));
        Assert.Equal([false, false, true, false], packet.Fields.Select(f => f.IsNullable));
        Assert.Equal(6 + 4 + 1 + 4, packet.MinimumSize);
        Assert.True(packet.HasVariableFields);
    }

    [Fact]
    public void PartialClasses_AreReadOnce()
        => Assert.Single(Analyze("[Packet] public partial class A; public partial class A { [SerializeOrder(0)] public int X; }"));

    [Fact]
    public void UnsupportedTypes_AreAllReported()
    {
        NotSupportedException error = Assert.Throws<NotSupportedException>(() => Analyze("""
            [Packet] public sealed class Bad
            {
                [SerializeOrder(0)] public object Thing;
                [SerializeOrder(1)] public int Fine;
                [SerializeOrder(2)] public Dictionary<string, int> Map;
            }
            """));

        Assert.Contains("Bad.Thing: type 'System.Object'", error.Message, StringComparison.Ordinal);
        Assert.Contains("Bad.Map: type 'System.Collections.Generic.Dictionary<System.String, System.Int32>'", error.Message, StringComparison.Ordinal);
        Assert.DoesNotContain("Fine", error.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void SharedOrders_AreReported()
    {
        NotSupportedException error = Assert.Throws<NotSupportedException>(() => Analyze(
            "[Packet] public sealed class Bad { [SerializeOrder(3)] public int A; [SerializeOrder(3)] public int B; }"));

        Assert.Contains("'A' and 'B' share order 3", error.Message, StringComparison.Ordinal);
    }

    private static List<PacketSchema> Analyze(string source)
    {
        CSharpCompilation compilation = CSharpCompilation.Create(
            "Contracts",
            [CSharpSyntaxTree.ParseText(Attributes + source)],
            [.. ((string)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES")!).Split(Path.PathSeparator)
                .Select(p => MetadataReference.CreateFromFile(p))],
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        Assert.DoesNotContain(compilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);
        return RoslynProjectAnalyzer.Analyze(compilation);
    }
}
