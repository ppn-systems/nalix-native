// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NXProto.Cli;

/// <summary>
/// Parses the command line.
/// </summary>
public static class CommandLineParser
{
    /// <summary>Returns the options, and an error message when they are not usable.</summary>
    public static (CliOptions Options, string? ErrorMessage) Parse(string[] args)
    {
        ArgumentNullException.ThrowIfNull(args);

        if (args.Length == 0 || args.Contains("--help") || args.Contains("-h"))
        {
            return (new CliOptions { ShowHelp = true }, null);
        }

        CliOptions options = new();
        for (int i = 0; i < args.Length; i++)
        {
            string name = args[i];
            if (name is "--verbose" or "-v")
            {
                options = options with { Verbose = true };
                continue;
            }

            if (name is not ("--project" or "-p" or "--assembly" or "-a" or "--c-out" or "--rust-out" or "--ts-out" or "-t"))
            {
                return Fail($"Unrecognized option '{name}'.");
            }

            if (++i == args.Length || args[i].StartsWith('-') || args[i].Length == 0)
            {
                return Fail($"Option '{name}' needs a value.");
            }

            string value = args[i];
            options = name switch
            {
                "--project" or "-p" => options with { ProjectPath = value },
                "--assembly" or "-a" => options with { AssemblyPath = value },
                "--c-out" => AddTarget(options, "c", value),
                "--rust-out" => AddTarget(options, "rust", value),
                _ => AddTarget(options, "typescript", value)
            };
        }

        if (options.ProjectPath is null && options.AssemblyPath is null)
        {
            return Fail("Missing required --project (-p) or --assembly (-a) argument.");
        }

        return options.Targets.Count == 0
            ? Fail("At least one target output directory (--c-out, --rust-out, or --ts-out) must be specified.")
            : (options, null);
    }

    /// <summary>Prints the help.</summary>
    public static void PrintHelp() => Console.WriteLine("""
        NXProto - Protocol Contract Code Generator
        ==========================================

        Generates C, Rust and TypeScript codecs from the C# packet contracts of a Nalix application.

        Usage:
          nxproto [options]

        Options:
          -p, --project <path>     Path to the C# project (.csproj) containing packet contracts
          -a, --assembly <path>    Path to the compiled C# assembly (.dll) containing packet contracts
          --c-out <dir>            Output directory for generated C headers and source
          --rust-out <dir>         Output directory for generated Rust modules
          -t, --ts-out <dir>       Output directory for generated TypeScript classes
          -v, --verbose            Enable verbose diagnostic output and stack traces
          -h, --help               Display command-line help documentation

        """);

    private static CliOptions AddTarget(CliOptions options, string language, string directory)
        => options with { Targets = [.. options.Targets, new GenerationTarget(language, directory)] };

    private static (CliOptions, string?) Fail(string message) => (new CliOptions(), message);
}
