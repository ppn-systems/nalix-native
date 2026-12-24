// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;

namespace NxProto.CommandLine;

/// <summary>
/// What the command line asks for.
/// </summary>
/// <param name="Contracts">C# projects and assemblies to read contracts from.</param>
/// <param name="Targets">Languages to generate and where to.</param>
/// <param name="Check">Whether to compare existing files with the contracts instead of writing them.</param>
/// <param name="Verbose">Whether to print details of failures.</param>
public sealed record CommandLineOptions(IReadOnlyList<string> Contracts, IReadOnlyList<CodecTarget> Targets, bool Check, bool Verbose);
