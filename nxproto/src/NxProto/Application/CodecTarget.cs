// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Application;

/// <summary>
/// A language to generate and where to.
/// </summary>
/// <param name="GeneratorId"><see cref="ICodecGenerator.Id"/> of the language.</param>
/// <param name="Directory">Output directory.</param>
public sealed record CodecTarget(string GeneratorId, string Directory);
