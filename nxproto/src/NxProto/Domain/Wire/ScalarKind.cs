// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Domain.Wire;

#pragma warning disable CA1720 // Names types: that is what its members are for

/// <summary>Number formats.</summary>
public enum ScalarKind
{
    /// <summary>One byte: 0 is false, anything else is true.</summary>
    Bool,

    /// <summary>Unsigned, 8 bits.</summary>
    UInt8,

    /// <summary>Signed, 8 bits.</summary>
    Int8,

    /// <summary>Unsigned, 16 bits. Also a UTF-16 code unit and the bits of a <see cref="Half"/>.</summary>
    UInt16,

    /// <summary>Signed, 16 bits.</summary>
    Int16,

    /// <summary>Unsigned, 32 bits.</summary>
    UInt32,

    /// <summary>Signed, 32 bits.</summary>
    Int32,

    /// <summary>Unsigned, 64 bits.</summary>
    UInt64,

    /// <summary>Signed, 64 bits. Also the ticks of times, and the kind and ticks of a <see cref="DateTime"/>.</summary>
    Int64,

    /// <summary>Unsigned, 128 bits.</summary>
    UInt128,

    /// <summary>Signed, 128 bits.</summary>
    Int128,

    /// <summary>IEEE 754, 32 bits.</summary>
    Single,

    /// <summary>IEEE 754, 64 bits.</summary>
    Double
}
