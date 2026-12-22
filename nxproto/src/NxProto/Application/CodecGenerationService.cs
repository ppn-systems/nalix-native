// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain;
using NxProto.Domain.Contracts;
using NxProto.Domain.Schemas;

namespace NxProto.Application;

/// <summary>
/// Reads contracts once and writes the codecs of every target.
/// </summary>
public sealed class CodecGenerationService(
    IReadOnlyList<IContractReader> readers,
    IReadOnlyList<ICodecGenerator> generators,
    IFileStore files)
{
    /// <summary>
    /// Generates code for the contracts in the file at <paramref name="contractsPath"/>. Nothing is written unless every
    /// file could be generated.
    /// </summary>
    /// <exception cref="NotSupportedException">There is no reader for the file, or no generator for a target.</exception>
    /// <exception cref="InvalidContractException">The contracts cannot be generated correctly.</exception>
    public async Task<GenerationReport> GenerateAsync(
        string contractsPath, IReadOnlyList<CodecTarget> targets, CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(contractsPath);
        ArgumentNullException.ThrowIfNull(targets);

        IContractReader reader = readers.FirstOrDefault(r => r.CanRead(contractsPath))
            ?? throw new NotSupportedException($"'{contractsPath}' is neither a C# project nor an assembly.");
        (CodecTarget Target, ICodecGenerator Generator)[] jobs = [.. targets.Select(t => (t, FindGenerator(t.GeneratorId)))];

        List<PacketSchema> packets = PacketSchemaFactory.Create(
            await reader.ReadAsync(contractsPath, cancellationToken).ConfigureAwait(false));
        if (packets.Count == 0)
        {
            throw new InvalidContractException([$"'{contractsPath}' has no class with [Packet]"]);
        }
        (CodecTarget Target, string Language, IReadOnlyList<GeneratedFile> Files)[] results =
            [.. jobs.Select(j => (j.Target, j.Generator.Language, j.Generator.Generate(packets)))];

        foreach ((CodecTarget target, _, IReadOnlyList<GeneratedFile> generated) in results)
        {
            foreach (GeneratedFile file in generated)
            {
                await files.WriteAsync(target.Directory, file, cancellationToken).ConfigureAwait(false);
            }
        }

        return new GenerationReport(
            packets.Count,
            [.. results.Select(r => new GeneratedOutput(r.Language, r.Target.Directory, [.. r.Files.Select(f => f.Path)]))]);
    }

    private ICodecGenerator FindGenerator(string id) => generators.FirstOrDefault(g => g.Id == id)
        ?? throw new NotSupportedException($"There is no generator for '{id}'.");
}
