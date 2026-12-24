// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;
using NxProto.Domain;
using NxProto.Domain.Contracts;
using NxProto.Domain.Schemas;
using Xunit;

namespace NxProto.Tests.Application;

public sealed class CodecGenerationServiceTests
{
    private readonly Store _store = new();

    [Fact]
    public async Task Generate_WritesTheFilesOfEveryTarget()
    {
        GenerationReport report = await Service(new Generator("a"), new Generator("b"))
            .GenerateAsync(["x.contracts"], [new("b", "out/b"), new("a", "out/a")]);

        Assert.Equal(1, report.PacketCount);
        Assert.Equal(["Language b", "Language a"], report.Outputs.Select(o => o.Language));
        Assert.Equal(["out/b/src/x.b", "out/a/src/x.a"], _store.Written);
    }

    [Fact]
    public async Task NothingIsWritten_WhenATargetFails()
    {
        CodecGenerationService service = Service(new Generator("a"), new Generator("b", fails: true));

        _ = await Assert.ThrowsAsync<InvalidOperationException>(() => service.GenerateAsync(["x.contracts"], [new("a", ""), new("b", "")]));
        _ = await Assert.ThrowsAsync<NotSupportedException>(() => service.GenerateAsync(["x.contracts"], [new("a", ""), new("c", "")]));
        _ = await Assert.ThrowsAsync<NotSupportedException>(() => service.GenerateAsync(["x.contracts", "x.txt"], [new("a", "")]));
        Assert.Empty(_store.Written);
    }

    [Fact]
    public async Task ContractsWithoutPackets_AreAnError()
    {
        InvalidContractException error = await Assert.ThrowsAsync<InvalidContractException>(
            () => Service(new Generator("a")).GenerateAsync(["x.contracts", "empty.contracts"], [new("a", "")]));

        Assert.Contains("'empty.contracts' has no class with [Packet]", error.Message, StringComparison.Ordinal);
        Assert.Empty(_store.Written);
    }

    [Fact]
    public async Task ServicesFindTheirPacketsInAnyOfTheContracts()
    {
        CodecGenerationService service = Service(new Generator("a"));

        _ = await service.GenerateAsync(["services.contracts", "x.contracts"], [new("a", "out")]);
        Assert.Equal(["out/src/x.a", "out/src/Calls.a"], _store.Written);

        InvalidContractException error = await Assert.ThrowsAsync<InvalidContractException>(
            () => service.GenerateAsync(["services.contracts", "y.contracts"], [new("a", "out")]));
        Assert.Equal(["App.ICalls.Send: 'App.x' is not among the packets of these contracts"], error.Problems);
    }

    [Fact]
    public async Task SeveralContracts_AreGeneratedTogether()
    {
        GenerationReport report = await Service(new Generator("a"))
            .GenerateAsync(["x.contracts", "y.contracts", "./x.contracts"], [new("a", "out")]);

        Assert.Equal(2, report.PacketCount);
        Assert.Equal(["out/src/x.a", "out/src/y.a"], _store.Written);
        Assert.Equal([Path.GetFullPath("z.contracts")], report.LeftOutProjects);
    }

    [Fact]
    public async Task OpcodesSharedAcrossContracts_AreAnError()
    {
        InvalidContractException error = await Assert.ThrowsAsync<InvalidContractException>(
            () => Service(new Generator("a")).GenerateAsync(["x.contracts", "yy.contracts", "yz.contracts"], [new("a", "")]));

        Assert.Equal(["App.yy and App.yz share opcode 0x0002"], error.Problems);
        Assert.Empty(_store.Written);
    }

    [Fact]
    public async Task Check_FindsWhatGeneratingWouldChange()
    {
        CodecGenerationService service = Service(new Generator("a"));
        CodecTarget[] targets = [new("a", "out")];
        _ = await service.GenerateAsync(["x.contracts"], targets);
        _store.Written.Clear();

        Assert.Empty((await service.CheckAsync(["x.contracts"], targets)).Outdated);
        _store.Files["out/src/x.a"] = "x\r\n";
        Assert.Empty((await service.CheckAsync(["x.contracts"], targets)).Outdated);

        _store.Files["out/src/x.a"] = "older\n";
        CheckReport report = await service.CheckAsync(["x.contracts", "y.contracts"], targets);
        Assert.Equal(
            [new OutdatedFile(Path.Combine("out", "src/x.a"), IsMissing: false), new OutdatedFile(Path.Combine("out", "src/y.a"), IsMissing: true)],
            report.Outdated);
        Assert.Equal((2, 1), (report.PacketCount, report.LeftOutProjects.Count));
        Assert.Empty(_store.Written);
    }

    private CodecGenerationService Service(params ICodecGenerator[] generators) => new([new Reader()], generators, _store);

    private sealed class Reader : IContractReader
    {
        public bool CanRead(string path) => path.EndsWith(".contracts", StringComparison.Ordinal);

        // A packet with the name of the file, whose first letter gives the opcode. All refer to x and z.
        public Task<ContractSet> ReadAsync(string path, CancellationToken cancellationToken = default)
        {
            string name = Path.GetFileNameWithoutExtension(path);
            if (name == "services")
            {
                ServiceMethod method = new("Send", new ContractType("System.Threading.Tasks.Task", []), [new ContractType("App.x", [])]);
                return Task.FromResult(new ContractSet([], [new ServiceContract("ICalls", "App.ICalls", [method])]));
            }
            return Task.FromResult(new ContractSet(name == "empty" ? [] : [new PacketContract(name, "App." + name, (ushort)(name[0] - 'x' + 1), [])], [])
            {
                OtherProjects = [Path.GetFullPath("x.contracts"), Path.GetFullPath("z.contracts")]
            });
        }
    }

    private sealed class Generator(string id, bool fails = false) : ICodecGenerator
    {
        public string Language => "Language " + id;

        public string Id => id;

        public IReadOnlyList<GeneratedFile> Generate(IReadOnlyList<PacketSchema> packets, IReadOnlyList<ServiceSchema> services)
            => fails ? throw new InvalidOperationException()
                : [.. packets.Select(p => p.Name).Concat(services.Select(s => s.Name)).Select(n => new GeneratedFile($"src/{n}.{id}", n + "\n"))];
    }

    private sealed class Store : IFileStore
    {
        public List<string> Written { get; } = [];

        public Dictionary<string, string> Files { get; } = [];

        public Task<string?> ReadAsync(string directory, string path, CancellationToken cancellationToken = default)
            => Task.FromResult(this.Files.GetValueOrDefault($"{directory}/{path}"));

        public Task WriteAsync(string directory, GeneratedFile file, CancellationToken cancellationToken = default)
        {
            this.Written.Add($"{directory}/{file.Path}");
            this.Files[$"{directory}/{file.Path}"] = file.Content;
            return Task.CompletedTask;
        }
    }
}
