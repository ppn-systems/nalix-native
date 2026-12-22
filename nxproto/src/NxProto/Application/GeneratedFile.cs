// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Application;

/// <summary>
/// A file to write.
/// </summary>
/// <param name="Path">Path below the output directory, with forward slashes.</param>
/// <param name="Content">Whole text.</param>
public sealed record GeneratedFile(string Path, string Content);
