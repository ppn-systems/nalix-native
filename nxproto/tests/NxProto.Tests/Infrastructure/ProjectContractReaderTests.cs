// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Runtime.CompilerServices;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using NxProto.Application;
using NxProto.CommandLine;
using NxProto.Domain.Contracts;
using NxProto.Infrastructure.Contracts;
using NxProto.Tests.Contracts;
using Xunit;

namespace NxProto.Tests.Infrastructure;

public sealed class ProjectContractReaderTests
{
    [Fact]
    public async Task AProject_HasTheContractsOfItsAssembly()
    {
        IReadOnlyList<PacketContract> project = (await new ProjectContractReader().ReadAsync(ContractsProject())).Packets;
        IReadOnlyList<PacketContract> assembly = (await new AssemblyContractReader().ReadAsync(typeof(AllTypes).Assembly.Location)).Packets;

        Assert.Equal(["AllTypes", "Collections", "Enumerations", "Members", "Structures", "Tuples"], project.Select(p => p.Name).Order());
        Assert.Equal(
            PacketSchemaFactory.Create(project).OrderBy(p => p.Name).Select(p => (p.Name, p.Opcode, string.Join('\n', p.Fields))),
            PacketSchemaFactory.Create(assembly).OrderBy(p => p.Name).Select(p => (p.Name, p.Opcode, string.Join('\n', p.Fields))));
        Assert.Equal(AllTypes.StaticOpCode, project.Single(p => p.Name == nameof(AllTypes)).Opcode);
    }

    [Fact]
    public async Task AReferencedProject_IsReadFromSource()
    {
        DirectoryInfo directory = Directory.CreateTempSubdirectory("nxproto_");
        try
        {
            // Its base class is in a project that was never built and that has several frameworks.
            string library = directory.CreateSubdirectory("Library").FullName;
            string packets = directory.CreateSubdirectory("Packets").FullName;
            await File.WriteAllTextAsync(Path.Combine(library, "Library.csproj"), """
                <Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><TargetFrameworks>net10.0;net8.0</TargetFrameworks></PropertyGroup></Project>
                """);
            await File.WriteAllTextAsync(Path.Combine(library, "Base.cs"), """
                namespace Library;
                public class PacketAttribute : System.Attribute { }
                public interface IPacketStaticOpcode { static abstract ushort StaticOpCode { get; } }
                public abstract class Base : IPacketStaticOpcode { public int Mixed { get; set; } public long Field; public static ushort StaticOpCode => 0x3000; }
                """);
            string project = Path.Combine(packets, "Packets.csproj");
            await File.WriteAllTextAsync(project, """
                <Project Sdk="Microsoft.NET.Sdk">
                  <PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup>
                  <ItemGroup><ProjectReference Include="../Library/Library.csproj" /></ItemGroup>
                </Project>
                """);
            await File.WriteAllTextAsync(Path.Combine(packets, "Hello.cs"), "[Library.Packet] public class Hello : Library.Base { public string? Text; }");

            ContractSet contracts = await new ProjectContractReader().ReadAsync(project);
            PacketContract hello = Assert.Single(contracts.Packets);
            Assert.Equal(["Mixed", "Field", "Text"], hello.Members.Select(m => m.Name));
            Assert.Equal(0x3000, hello.Opcode);
            Assert.Empty(contracts.OtherProjects);
        }
        finally
        {
            directory.Delete(recursive: true);
        }
    }

    [Fact]
    public async Task PacketsOfReferencedProjects_AreNamedOrMergedWhenGiven()
    {
        DirectoryInfo directory = Directory.CreateTempSubdirectory("nxproto_");
        try
        {
            const string Declarations = """
                namespace Shared;
                public class PacketAttribute : System.Attribute { }
                public class GenerateFormatterAttribute : System.Attribute { }
                [GenerateFormatter] public struct Position { public int X; }
                [Packet] public class Login { public const ushort OpCode = 0x3001; public Position Start; }
                """;
            string shared = await WriteProjectAsync(directory, "Shared", Declarations);
            string game = await WriteProjectAsync(directory, "Game", """
                [Shared.Packet] public class Move { public const ushort OpCode = 0x3002; public Shared.Position To; }
                """, "Shared");
            string output = Path.Combine(directory.FullName, "out");

            (int code, string text, string errors) = await RunAsync(game, "--rust", output);
            Assert.Equal((0, ""), (code, errors));
            Assert.Contains("Packets: 1", text, StringComparison.Ordinal);
            Assert.Contains($"note: The packets of '{shared}' are left out.", text, StringComparison.Ordinal);

            (code, text, errors) = await RunAsync(game, shared, "--rust", output);
            Assert.Equal((0, ""), (code, errors));
            Assert.Contains("Packets: 2", text, StringComparison.Ordinal);
            Assert.DoesNotContain("note:", text, StringComparison.Ordinal);
            string module = await File.ReadAllTextAsync(Path.Combine(output, "src", "packets.rs"));
            Assert.Equal(2, module.Split("pub struct Position {").Length);

            _ = await WriteProjectAsync(directory, "Shared", Declarations.Replace("0x3001", "0x3002", StringComparison.Ordinal));
            (code, _, errors) = await RunAsync(game, shared, "--rust", output);
            Assert.Equal(1, code);
            Assert.Contains("Move and Shared.Login share opcode 0x3002", errors, StringComparison.Ordinal);
        }
        finally
        {
            directory.Delete(recursive: true);
        }
    }

    [Fact]
    public void AnOpcodeThatIsMissing_IsRefused()
    {
        CSharpCompilation compilation = CSharpCompilation.Create("Contracts", [CSharpSyntaxTree.ParseText("""
            class PacketAttribute : System.Attribute { }
            interface IPacketStaticOpcode { static abstract ushort StaticOpCode { get; } }
            [Packet] public class A : IPacketStaticOpcode { public const ushort OpCode = 5; }
            """)], [MetadataReference.CreateFromFile(typeof(object).Assembly.Location)]);

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() => ProjectContractReader.Read(compilation));
        Assert.Contains("The opcode of 'A' cannot be found", error.Message, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData("[Packet] public class A { [SerializeOrder(0)] public int X; [SerializeOrder(1)] public int Y; }")]
    [InlineData("[RpcService] public interface IA { RpcCall<int> Ask(int a); }")]
    public void MissingPackages_AreNamedAsTheCause(string source)
    {
        CSharpCompilation compilation = CSharpCompilation.Create("Contracts", [CSharpSyntaxTree.ParseText(source)]);

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() => ProjectContractReader.Read(compilation));
        Assert.Contains("dotnet restore", error.Message, StringComparison.Ordinal);
    }

    private static async Task<string> WriteProjectAsync(DirectoryInfo directory, string name, string source, params string[] references)
    {
        string folder = directory.CreateSubdirectory(name).FullName;
        string project = Path.Combine(folder, name + ".csproj");
        await File.WriteAllTextAsync(Path.Combine(folder, "Packets.cs"), source).ConfigureAwait(false);
        await File.WriteAllTextAsync(project, $"""
            <Project Sdk="Microsoft.NET.Sdk">
              <PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup>
              <ItemGroup>{string.Concat(references.Select(r => $"<ProjectReference Include=\"../{r}/{r}.csproj\" />"))}</ItemGroup>
            </Project>
            """).ConfigureAwait(false);
        return project;
    }

    private static async Task<(int Code, string Output, string Errors)> RunAsync(params string[] args)
    {
        using StringWriter output = new();
        using StringWriter errors = new();
        int code = await Program.RunAsync(args, output, errors).ConfigureAwait(false);
        return (code, output.ToString(), errors.ToString());
    }

    internal static string ContractsProject([CallerFilePath] string path = "") => Path.GetFullPath(Path.Combine(
        Path.GetDirectoryName(path)!, "..", "..", "NxProto.Tests.Contracts", "NxProto.Tests.Contracts.csproj"));
}
