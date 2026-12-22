// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Domain.Wire;

#pragma warning disable CA1720 // Names types: that is what its members are for

/// <summary>Fixed-size values with an inner layout of their own.</summary>
public enum OpaqueKind
{
    /// <summary>16 raw bytes.</summary>
    Bytes16,

    /// <summary>32 raw bytes.</summary>
    Bytes32,

    /// <summary>64 raw bytes.</summary>
    Bytes64,

    /// <summary>The memory layout of a .NET Guid.</summary>
    Guid,

    /// <summary>The memory layout of a .NET decimal: low, middle, high and flags, each int32.</summary>
    Decimal,

    /// <summary>UTC ticks (int64), offset in minutes (int16) and 6 zero bytes.</summary>
    DateTimeOffset
}
