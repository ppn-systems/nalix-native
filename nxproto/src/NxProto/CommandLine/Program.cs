// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;
using NxProto.Infrastructure.Contracts;
using NxProto.Infrastructure.Files;
using NxProto.Infrastructure.Generators.C;
using NxProto.Infrastructure.Generators.Python;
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

        ICodecGenerator[] generators = [new CCodecGenerator(), new RustCodecGenerator(), new TypeScriptCodecGenerator(), new PythonCodecGenerator()];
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

        IContractReader[] readers = [new ProjectContractReader(), new AssemblyContractReader()];
        try
        {
            CodecGenerationService service = new(readers, generators, new DiskFileStore());
            if (options.Check)
            {
                CheckReport check = await service.CheckAsync(options.Contracts, options.Targets).ConfigureAwait(false);
                await PrintAsync(check, args, output, errors).ConfigureAwait(false);
                return check.Outdated.Count == 0 ? Success : Failure;
            }
            GenerationReport report = await service.GenerateAsync(options.Contracts, options.Targets).ConfigureAwait(false);
            await PrintAsync(report, output).ConfigureAwait(false);
            return Success;
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            await errors.WriteLineAsync($"error: {(options.Verbose ? ex : ex.Message)}").ConfigureAwait(false);
            return Failure;
        }
    }

    private static async Task PrintAsync(CheckReport report, IReadOnlyList<string> args, TextWriter output, TextWriter errors)
    {
        await PrintAsync(report.PacketCount, report.LeftOutProjects, output).ConfigureAwait(false);
        if (report.Outdated.Count == 0)
        {
            await output.WriteLineAsync("The generated code is up to date.").ConfigureAwait(false);
            return;
        }
        await errors.WriteLineAsync("error: The generated code is not up to date:").ConfigureAwait(false);
        foreach (OutdatedFile file in report.Outdated)
        {
            await errors.WriteLineAsync($"  {file.Path}{(file.IsMissing ? " (missing)" : "")}").ConfigureAwait(false);
        }
        string update = string.Join(' ', args.Where(a => a != "--check").Select(a => a.Contains(' ', StringComparison.Ordinal) ? $"\"{a}\"" : a));
        await errors.WriteLineAsync($"To update it, run: nxproto {update}").ConfigureAwait(false);
    }

    private static async Task PrintAsync(int packetCount, IReadOnlyList<string> leftOutProjects, TextWriter output)
    {
        await output.WriteLineAsync($"Packets: {packetCount}").ConfigureAwait(false);
        foreach (string project in leftOutProjects)
        {
            await output.WriteLineAsync($"note: The packets of '{project}' are left out. Add it to the contracts to generate them, too.").ConfigureAwait(false);
        }
    }

    private static async Task PrintAsync(GenerationReport report, TextWriter output)
    {
        await PrintAsync(report.PacketCount, report.LeftOutProjects, output).ConfigureAwait(false);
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
