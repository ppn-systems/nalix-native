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
            .GenerateAsync("x.contracts", [new("b", "out/b"), new("a", "out/a")]);

        Assert.Equal(1, report.PacketCount);
        Assert.Equal(["Language b", "Language a"], report.Outputs.Select(o => o.Language));
        Assert.Equal(["out/b/src/Hello.b", "out/a/src/Hello.a"], _store.Written);
    }

    [Fact]
    public async Task NothingIsWritten_WhenATargetFails()
    {
        CodecGenerationService service = Service(new Generator("a"), new Generator("b", fails: true));

        _ = await Assert.ThrowsAsync<InvalidOperationException>(() => service.GenerateAsync("x.contracts", [new("a", ""), new("b", "")]));
        _ = await Assert.ThrowsAsync<NotSupportedException>(() => service.GenerateAsync("x.contracts", [new("a", ""), new("c", "")]));
        _ = await Assert.ThrowsAsync<NotSupportedException>(() => service.GenerateAsync("x.txt", [new("a", "")]));
        Assert.Empty(_store.Written);
    }

    [Fact]
    public async Task ContractsWithoutPackets_AreAnError()
    {
        InvalidContractException error = await Assert.ThrowsAsync<InvalidContractException>(
            () => Service(new Generator("a")).GenerateAsync("empty.contracts", [new("a", "")]));

        Assert.Contains("'empty.contracts' has no class with [Packet]", error.Message, StringComparison.Ordinal);
        Assert.Empty(_store.Written);
    }

    private CodecGenerationService Service(params ICodecGenerator[] generators) => new([new Reader()], generators, _store);

    private sealed class Reader : IContractReader
    {
        public bool CanRead(string path) => path.EndsWith(".contracts", StringComparison.Ordinal);

        public Task<IReadOnlyList<PacketContract>> ReadAsync(string path, CancellationToken cancellationToken = default)
            => Task.FromResult<IReadOnlyList<PacketContract>>(
                path.StartsWith("empty", StringComparison.Ordinal) ? [] : [new PacketContract("Hello", "App.Hello", 1, [])]);
    }

    private sealed class Generator(string id, bool fails = false) : ICodecGenerator
    {
        public string Language => "Language " + id;

        public string Id => id;

        public IReadOnlyList<GeneratedFile> Generate(IReadOnlyList<PacketSchema> packets)
            => fails ? throw new InvalidOperationException() : [.. packets.Select(p => new GeneratedFile($"src/{p.Name}.{id}", ""))];
    }

    private sealed class Store : IFileStore
    {
        public List<string> Written { get; } = [];

        public Task WriteAsync(string directory, GeneratedFile file, CancellationToken cancellationToken = default)
        {
            this.Written.Add($"{directory}/{file.Path}");
            return Task.CompletedTask;
        }
    }
}
