// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Runtime.CompilerServices;
using Microsoft.CodeAnalysis.CSharp;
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
        IReadOnlyList<PacketContract> project = await new ProjectContractReader().ReadAsync(ContractsProject());
        IReadOnlyList<PacketContract> assembly = await new AssemblyContractReader().ReadAsync(typeof(AllTypes).Assembly.Location);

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
                <Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><TargetFrameworks>net10.0;netstandard2.0</TargetFrameworks></PropertyGroup></Project>
                """);
            await File.WriteAllTextAsync(Path.Combine(library, "Base.cs"), """
                namespace Library;
                public class PacketAttribute : System.Attribute { }
                public abstract class Base { public int Mixed { get; set; } public long Field; }
                """);
            string project = Path.Combine(packets, "Packets.csproj");
            await File.WriteAllTextAsync(project, """
                <Project Sdk="Microsoft.NET.Sdk">
                  <PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup>
                  <ItemGroup><ProjectReference Include="../Library/Library.csproj" /></ItemGroup>
                </Project>
                """);
            await File.WriteAllTextAsync(Path.Combine(packets, "Hello.cs"), "[Library.Packet] public class Hello : Library.Base { public string? Text; }");

            PacketContract hello = Assert.Single(await new ProjectContractReader().ReadAsync(project));
            Assert.Equal(["Mixed", "Field", "Text"], hello.Members.Select(m => m.Name));
        }
        finally
        {
            directory.Delete(recursive: true);
        }
    }

    [Fact]
    public void MissingPackages_AreNamedAsTheCause()
    {
        CSharpCompilation compilation = CSharpCompilation.Create(
            "Contracts", [CSharpSyntaxTree.ParseText("[Packet] public class A { [SerializeOrder(0)] public int X; [SerializeOrder(1)] public int Y; }")]);

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() => ProjectContractReader.Read(compilation));
        Assert.Contains("dotnet restore", error.Message, StringComparison.Ordinal);
    }

    internal static string ContractsProject([CallerFilePath] string path = "") => Path.GetFullPath(Path.Combine(
        Path.GetDirectoryName(path)!, "..", "..", "NxProto.Tests.Contracts", "NxProto.Tests.Contracts.csproj"));
}
