// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain;
using NxProto.Domain.Contracts;
using NxProto.Domain.Schemas;

namespace NxProto.Application;

/// <summary>
/// Reads contracts once and writes or checks the codecs of every target.
/// </summary>
public sealed class CodecGenerationService(
    IReadOnlyList<IContractReader> readers,
    IReadOnlyList<ICodecGenerator> generators,
    IFileStore files)
{
    /// <summary>
    /// Generates code for the contracts in the given files, all together. Nothing is written unless every file could be
    /// generated.
    /// </summary>
    /// <exception cref="NotSupportedException">There is no reader for a file, or no generator for a target.</exception>
    /// <exception cref="InvalidContractException">The contracts cannot be generated correctly.</exception>
    public async Task<GenerationReport> GenerateAsync(
        IReadOnlyList<string> contracts, IReadOnlyList<CodecTarget> targets, CancellationToken cancellationToken = default)
    {
        Generation generation = await this.RunAsync(contracts, targets, cancellationToken).ConfigureAwait(false);
        foreach ((CodecTarget target, _, IReadOnlyList<GeneratedFile> generated) in generation.Results)
        {
            foreach (GeneratedFile file in generated)
            {
                await files.WriteAsync(target.Directory, file, cancellationToken).ConfigureAwait(false);
            }
        }

        return new GenerationReport(
            generation.PacketCount,
            [.. generation.Results.Select(r => new GeneratedOutput(r.Language, r.Target.Directory, [.. r.Files.Select(f => f.Path)]))],
            generation.LeftOutProjects);
    }

    /// <summary>
    /// Finds files that <see cref="GenerateAsync"/> would change, and writes nothing. How lines end makes no difference, as
    /// Git may change it.
    /// </summary>
    /// <exception cref="NotSupportedException">There is no reader for a file, or no generator for a target.</exception>
    /// <exception cref="InvalidContractException">The contracts cannot be generated correctly.</exception>
    public async Task<CheckReport> CheckAsync(
        IReadOnlyList<string> contracts, IReadOnlyList<CodecTarget> targets, CancellationToken cancellationToken = default)
    {
        Generation generation = await this.RunAsync(contracts, targets, cancellationToken).ConfigureAwait(false);
        List<OutdatedFile> outdated = [];
        foreach ((CodecTarget target, _, IReadOnlyList<GeneratedFile> generated) in generation.Results)
        {
            foreach (GeneratedFile file in generated)
            {
                string? existing = await files.ReadAsync(target.Directory, file.Path, cancellationToken).ConfigureAwait(false);
                if (existing?.ReplaceLineEndings("\n") != file.Content.ReplaceLineEndings("\n"))
                {
                    outdated.Add(new OutdatedFile(Path.Combine(target.Directory, file.Path), existing is null));
                }
            }
        }
        return new CheckReport(generation.PacketCount, outdated, generation.LeftOutProjects);
    }

    private async Task<Generation> RunAsync(
        IReadOnlyList<string> contracts, IReadOnlyList<CodecTarget> targets, CancellationToken cancellationToken)
    {
        ArgumentNullException.ThrowIfNull(contracts);
        ArgumentNullException.ThrowIfNull(targets);

        // The same file twice would clash with itself.
        (string Path, IContractReader Reader)[] sources = [.. contracts.DistinctBy(Path.GetFullPath).Select(path => (path, this.FindReader(path)))];
        (CodecTarget Target, ICodecGenerator Generator)[] jobs = [.. targets.Select(t => (t, this.FindGenerator(t.GeneratorId)))];

        List<PacketContract> declared = [];
        List<ServiceContract> services = [];
        List<string> others = [];
        foreach ((string path, IContractReader reader) in sources)
        {
            ContractSet set = await reader.ReadAsync(path, cancellationToken).ConfigureAwait(false);
            if (set.Packets.Count == 0 && set.Services.Count == 0)
            {
                throw new InvalidContractException([$"'{path}' has no class with [Packet]"]);
            }
            declared.AddRange(set.Packets);
            services.AddRange(set.Services);
            others.AddRange(set.OtherProjects);
        }

        (List<PacketSchema> packets, List<ServiceSchema> calls) = PacketSchemaFactory.Create(declared, services);
        return new Generation(
            packets.Count,
            [.. jobs.Select(j => (j.Target, j.Generator.Language, j.Generator.Generate(packets, calls)))],
            [.. others.Distinct().Except(sources.Select(s => Path.GetFullPath(s.Path)))]);
    }

    private IContractReader FindReader(string path) => readers.FirstOrDefault(r => r.CanRead(path))
        ?? throw new NotSupportedException($"'{path}' is neither a C# project nor an assembly.");

    private ICodecGenerator FindGenerator(string id) => generators.FirstOrDefault(g => g.Id == id)
        ?? throw new NotSupportedException($"There is no generator for '{id}'.");

    private sealed record Generation(
        int PacketCount,
        IReadOnlyList<(CodecTarget Target, string Language, IReadOnlyList<GeneratedFile> Files)> Results,
        IReadOnlyList<string> LeftOutProjects);
}
