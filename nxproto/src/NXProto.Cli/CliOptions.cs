// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NXProto.Cli;

/// <summary>
/// What the command line asks for.
/// </summary>
public sealed record CliOptions
{
    /// <summary>C# project to read contracts from.</summary>
    public string? ProjectPath { get; init; }

    /// <summary>Compiled assembly to read contracts from, when there is no project.</summary>
    public string? AssemblyPath { get; init; }

    /// <summary>Languages to generate and where.</summary>
    public IReadOnlyList<GenerationTarget> Targets { get; init; } = [];

    /// <summary>Whether to print details of failures.</summary>
    public bool Verbose { get; init; }

    /// <summary>Whether to print the help and do nothing else.</summary>
    public bool ShowHelp { get; init; }
}

/// <summary>
/// A language to generate and the directory to write it to.
/// </summary>
public sealed record GenerationTarget(string Language, string Directory);
