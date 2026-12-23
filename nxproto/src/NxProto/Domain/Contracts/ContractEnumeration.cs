// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Wire;

namespace NxProto.Domain.Contracts;

/// <summary>
/// What a C# enum consists of.
/// </summary>
/// <param name="Underlying">The integer type behind it.</param>
/// <param name="Values">Its members as declared.</param>
/// <param name="IsFlags">Whether it has <see cref="FlagsAttribute"/>.</param>
public sealed record ContractEnumeration(ContractType Underlying, IReadOnlyList<WireEnumValue> Values, bool IsFlags)
{
    /// <summary>Whether both have the same type and members.</summary>
    public bool Equals(ContractEnumeration? other)
        => other is not null && this.Underlying.Equals(other.Underlying) && this.IsFlags == other.IsFlags
        && this.Values.SequenceEqual(other.Values);

    /// <inheritdoc/>
    public override int GetHashCode() => HashCode.Combine(this.Underlying, this.Values.Count);
}
