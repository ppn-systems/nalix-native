// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Application;

/// <summary>
/// How existing files compare with the contracts.
/// </summary>
/// <param name="PacketCount">Number of packets found.</param>
/// <param name="Outdated">Files that would change, in the order the targets were given.</param>
/// <param name="LeftOutProjects"><see cref="GenerationReport.LeftOutProjects"/>.</param>
public sealed record CheckReport(int PacketCount, IReadOnlyList<OutdatedFile> Outdated, IReadOnlyList<string> LeftOutProjects);

/// <summary>
/// A file that is not as it would be generated.
/// </summary>
/// <param name="Path">Path with the output directory.</param>
/// <param name="IsMissing">Whether there is no such file.</param>
public sealed record OutdatedFile(string Path, bool IsMissing);
