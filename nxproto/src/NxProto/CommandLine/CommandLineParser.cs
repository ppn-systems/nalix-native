// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;

namespace NxProto.CommandLine;

/// <summary>
/// Parses the command line. Every generator has an option named after its <see cref="ICodecGenerator.Id"/>.
/// </summary>
public sealed class CommandLineParser(IReadOnlyList<ICodecGenerator> generators)
{
    /// <summary>Text for <c>--help</c>.</summary>
    public string Help => $"""
        Generates packet codecs from the C# packet contracts of a Nalix application.

        Usage:
          nxproto <contracts>... <targets> [options]

        Contracts:
          C# projects (.csproj), or assemblies (.dll) with their dependencies next to them.
          The packets of all of them go into the same files.

        Targets (at least one):
        {string.Join('\n', generators.Select(g => $"  {$"--{g.Id} <directory>",-22} Generate {g.Language}"))}

        Options:
              --check            Write nothing; fail when files differ from the contracts
          -v, --verbose          Print details of failures
          -h, --help             Print this help
              --version          Print the version

        """;

    /// <summary>Returns what the arguments ask for.</summary>
    /// <exception cref="UsageException">The arguments make no sense.</exception>
    public CommandLineOptions Parse(IReadOnlyList<string> args)
    {
        ArgumentNullException.ThrowIfNull(args);

        List<string> contracts = [];
        bool check = false;
        bool verbose = false;
        List<CodecTarget> targets = [];
        for (int i = 0; i < args.Count; i++)
        {
            string arg = args[i];
            if (arg is "-v" or "--verbose")
            {
                verbose = true;
            }
            else if (arg == "--check")
            {
                check = true;
            }
            else if (generators.FirstOrDefault(g => arg == "--" + g.Id) is { } generator)
            {
                string? directory = i + 1 < args.Count ? args[++i] : null;
                if (string.IsNullOrEmpty(directory) || directory.StartsWith('-'))
                {
                    throw new UsageException($"'{arg}' needs a directory.");
                }
                targets.Add(new CodecTarget(generator.Id, directory));
            }
            else if (arg.StartsWith('-') || arg.Length == 0)
            {
                throw new UsageException($"Unknown option '{arg}'.");
            }
            else
            {
                contracts.Add(arg);
            }
        }

        return contracts.Count == 0 ? throw new UsageException("The C# project or assembly with the contracts is missing.")
            : targets.Count == 0 ? throw new UsageException($"Give at least one target: {string.Join(", ", generators.Select(g => "--" + g.Id))}.")
            : new CommandLineOptions(contracts, targets, check, verbose);
    }
}
