// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NXProto.Core.Contracts;
using NXProto.Core.Models;
using NXProto.Engine.Analysis;
using NXProto.Engine.Generators;

namespace NXProto.Cli;

/// <summary>
/// Reads the contracts once and writes the files of every target.
/// </summary>
public static class GenerationRunner
{
    /// <summary>Runs the generation and returns the exit code.</summary>
    public static async Task<int> RunAsync(CliOptions options, IGeneratorFactory? factory = null)
    {
        ArgumentNullException.ThrowIfNull(options);
        factory ??= new GeneratorFactory();

        // Before anything is written, so that a failure leaves no partial output.
        (ICodeGenerator Generator, string Directory)[] targets = [.. options.Targets.Select(t => (
            factory.GetGenerator(t.Language) ?? throw new InvalidOperationException($"No generator for '{t.Language}'."),
            t.Directory))];

        (IContractAnalyzer analyzer, string path) = options.ProjectPath is not null
            ? ((IContractAnalyzer)new RoslynProjectAnalyzer(), options.ProjectPath)
            : (new ReflectionAssemblyAnalyzer(), options.AssemblyPath ?? throw new ArgumentException("No contracts given.", nameof(options)));

        Console.WriteLine($"Analyzing {path}");
        IReadOnlyList<PacketSchema> packets = await analyzer.AnalyzeAsync(path).ConfigureAwait(false);
        Console.WriteLine($"Discovered {packets.Count} packet definition(s).\n");

        foreach ((ICodeGenerator generator, string directory) in targets)
        {
            Console.WriteLine($"{generator.LanguageName} -> {directory}");
            foreach (GeneratedFile file in generator.Generate(packets))
            {
                await WriteAsync(file, directory).ConfigureAwait(false);
                Console.WriteLine($"  + {Path.Combine(file.RelativePath, file.FileName)}");
            }
        }

        Console.WriteLine("\nCode generation completed successfully.");
        return 0;
    }

    private static async Task WriteAsync(GeneratedFile file, string root)
    {
        string directory = Path.Combine(Path.GetFullPath(root), file.RelativePath);
        _ = Directory.CreateDirectory(directory);
        await File.WriteAllTextAsync(Path.Combine(directory, file.FileName), file.Content).ConfigureAwait(false);
    }
}
