// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Application;

/// <summary>
/// What a generation produced.
/// </summary>
/// <param name="PacketCount">Number of packets found.</param>
/// <param name="Outputs">Files of each target, in the order the targets were given.</param>
/// <param name="LeftOutProjects">Projects that the contracts refer to and whose packets were not asked for.</param>
public sealed record GenerationReport(int PacketCount, IReadOnlyList<GeneratedOutput> Outputs, IReadOnlyList<string> LeftOutProjects);

/// <summary>
/// The files written for one target.
/// </summary>
public sealed record GeneratedOutput(string Language, string Directory, IReadOnlyList<string> Files);
