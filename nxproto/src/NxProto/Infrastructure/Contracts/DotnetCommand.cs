// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.ComponentModel;
using System.Diagnostics;

namespace NxProto.Infrastructure.Contracts;

/// <summary>
/// Runs the <c>dotnet</c> command of the .NET SDK.
/// </summary>
internal static class DotnetCommand
{
    private const string RuntimeName = "Microsoft.NETCore.App ";

    /// <summary>Runs the command in a folder and returns what it prints.</summary>
    /// <exception cref="InvalidOperationException">The command is missing or fails.</exception>
    public static async Task<string> RunAsync(string directory, IEnumerable<string> arguments, CancellationToken cancellationToken)
    {
        // Set by the SDK for tools it starts itself.
        string command = Environment.GetEnvironmentVariable("DOTNET_HOST_PATH") is { Length: > 0 } host ? host : "dotnet";
        ProcessStartInfo start = new(command, arguments)
        {
            WorkingDirectory = directory,
            RedirectStandardOutput = true,
            RedirectStandardError = true
        };

        Process process;
        try
        {
            process = Process.Start(start)!;
        }
        catch (Win32Exception ex)
        {
            throw new InvalidOperationException("Contracts cannot be read without the .NET SDK: 'dotnet' was not found.", ex);
        }

        using (process)
        {
            Task<string> output = process.StandardOutput.ReadToEndAsync(cancellationToken);
            Task<string> errors = process.StandardError.ReadToEndAsync(cancellationToken);
            await process.WaitForExitAsync(cancellationToken).ConfigureAwait(false);
            string text = await output.ConfigureAwait(false);
            return process.ExitCode == 0
                ? text
                : throw new InvalidOperationException($"{text}{await errors.ConfigureAwait(false)}".Trim());
        }
    }

    /// <summary>Returns the folder with the assemblies of the newest .NET that is installed.</summary>
    public static async Task<string> FindRuntimeAsync(CancellationToken cancellationToken)
    {
        // Each line looks like this: Microsoft.NETCore.App 10.0.1 [/usr/share/dotnet/shared/Microsoft.NETCore.App]
        string runtimes = await RunAsync(Environment.CurrentDirectory, ["--list-runtimes"], cancellationToken).ConfigureAwait(false);
        return runtimes.Split('\n', StringSplitOptions.TrimEntries)
            .Where(line => line.StartsWith(RuntimeName, StringComparison.Ordinal))
            .Select(line => line[RuntimeName.Length..].TrimEnd(']').Split(" [", 2))
            .OrderByDescending(parts => Version.TryParse(parts[0].Split('-')[0], out Version? version) ? version : new Version())
            .Select(parts => Path.Combine(parts[1], parts[0]))
            .FirstOrDefault() ?? throw new InvalidOperationException("No .NET runtime is installed.");
    }
}
