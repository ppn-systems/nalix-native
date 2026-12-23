// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.CommandLine;

/// <summary>
/// The command line cannot be understood.
/// </summary>
public sealed class UsageException(string message) : Exception(message);
