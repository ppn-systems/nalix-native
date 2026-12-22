// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Domain.Contracts;

/// <summary>
/// The contracts cannot be generated correctly.
/// </summary>
/// <param name="problems">Everything that is wrong, one entry for each member concerned.</param>
public sealed class InvalidContractException(IReadOnlyList<string> problems)
    : Exception("The contracts cannot be generated:" + string.Concat(problems.Select(p => Environment.NewLine + "  - " + p)))
{
    /// <summary>Everything that is wrong.</summary>
    public IReadOnlyList<string> Problems { get; } = problems;
}
