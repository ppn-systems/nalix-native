// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;
using NxProto.Infrastructure.Contracts;
using NxProto.Infrastructure.Files;
using NxProto.Infrastructure.Generators.C;
using NxProto.Infrastructure.Generators.Rust;
using NxProto.Infrastructure.Generators.TypeScript;

namespace NxProto.CommandLine;

/// <summary>
/// Puts the tool together and runs it.
/// </summary>
public static class Program
{
    private const int Success = 0;
    private const int Failure = 1;
    private const int WrongUsage = 2;

    /// <summary>Entry point.</summary>
    public static Task<int> Main(string[] args) => RunAsync(args, Console.Out, Console.Error);

    /// <summary>Runs the tool and returns its exit code.</summary>
    public static async Task<int> RunAsync(IReadOnlyList<string> args, TextWriter output, TextWriter errors)
    {
        ArgumentNullException.ThrowIfNull(args);
        ArgumentNullException.ThrowIfNull(output);
        ArgumentNullException.ThrowIfNull(errors);

        ICodecGenerator[] generators = [new CCodecGenerator(), new RustCodecGenerator(), new TypeScriptCodecGenerator()];
        CommandLineParser parser = new(generators);
        if (args.Count == 0 || args.Contains("-h") || args.Contains("--help"))
        {
            await output.WriteAsync(parser.Help).ConfigureAwait(false);
            return Success;
        }
        if (args.Contains("--version"))
        {
            await output.WriteLineAsync($"nxproto {typeof(Program).Assembly.GetName().Version?.ToString(3)}").ConfigureAwait(false);
            return Success;
        }

        CommandLineOptions options;
        try
        {
            options = parser.Parse(args);
        }
        catch (UsageException ex)
        {
            await errors.WriteLineAsync($"error: {ex.Message}\nRun 'nxproto --help' for help.").ConfigureAwait(false);
            return WrongUsage;
        }

        IContractReader[] readers =
        [
            new ProjectContractReader(message => errors.WriteLine($"warning: {message}")),
            new AssemblyContractReader()
        ];
        try
        {
            GenerationReport report = await new CodecGenerationService(readers, generators, new DiskFileStore())
                .GenerateAsync(options.ContractsPath, options.Targets).ConfigureAwait(false);
            await PrintAsync(report, output).ConfigureAwait(false);
            return Success;
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            await errors.WriteLineAsync($"error: {(options.Verbose ? ex : ex.Message)}").ConfigureAwait(false);
            return Failure;
        }
    }

    private static async Task PrintAsync(GenerationReport report, TextWriter output)
    {
        await output.WriteLineAsync($"Packets: {report.PacketCount}").ConfigureAwait(false);
        foreach (GeneratedOutput generated in report.Outputs)
        {
            await output.WriteLineAsync($"{generated.Language}: {generated.Directory}").ConfigureAwait(false);
            foreach (string file in generated.Files)
            {
                await output.WriteLineAsync($"  {file}").ConfigureAwait(false);
            }
        }
    }
}
