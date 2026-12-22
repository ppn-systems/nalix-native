// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NXProto.Core.Models;

/// <summary>
/// How a value travels on the wire, independent of the C# type it comes from and of the languages it is generated for.
/// Each generator maps wire types to its own language.
/// </summary>
public abstract record WireType
{
    private WireType() { }

    /// <summary>Smallest number of bytes a value takes.</summary>
    public abstract int MinimumSize { get; }

    /// <summary>Whether values differ in size.</summary>
    public virtual bool IsVariable => false;

    /// <summary>A number, little-endian.</summary>
    public sealed record Scalar(ScalarKind Kind) : WireType
    {
        /// <inheritdoc/>
        public override int MinimumSize => this.Kind switch
        {
            ScalarKind.Bool or ScalarKind.UInt8 or ScalarKind.Int8 => 1,
            ScalarKind.UInt16 or ScalarKind.Int16 => 2,
            ScalarKind.UInt32 or ScalarKind.Int32 or ScalarKind.Single => 4,
            ScalarKind.UInt64 or ScalarKind.Int64 or ScalarKind.Double => 8,
            ScalarKind.UInt128 or ScalarKind.Int128 => 16,
            _ => throw new InvalidOperationException($"Unknown scalar kind '{this.Kind}'.")
        };
    }

    /// <summary>A fixed number of bytes that are copied as they are.</summary>
    public sealed record Opaque(OpaqueKind Kind) : WireType
    {
        /// <inheritdoc/>
        public override int MinimumSize => this.Kind switch
        {
            OpaqueKind.Bytes16 or OpaqueKind.Guid or OpaqueKind.Decimal or OpaqueKind.DateTimeOffset => 16,
            OpaqueKind.Bytes32 => 32,
            OpaqueKind.Bytes64 => 64,
            _ => throw new InvalidOperationException($"Unknown opaque kind '{this.Kind}'.")
        };
    }

    /// <summary>The packet header every packet starts with.</summary>
    public sealed record Header : WireType
    {
        /// <inheritdoc/>
        public override int MinimumSize => Constants.ProtocolConstants.PacketHeaderSize;
    }

    /// <summary>A type behind an int32 length or count, where -1 stands for null.</summary>
    public abstract record Prefixed : WireType
    {
        private protected Prefixed() { }

        /// <inheritdoc/>
        public sealed override int MinimumSize => sizeof(int);

        /// <inheritdoc/>
        public sealed override bool IsVariable => true;
    }

    /// <summary>Length in bytes, then UTF-8 text.</summary>
    public sealed record Text : Prefixed;

    /// <summary>Length, then raw bytes.</summary>
    public sealed record Binary : Prefixed;

    /// <summary>Count, then that many elements, each as it would travel on its own.</summary>
    public sealed record Sequence(WireType Element) : Prefixed;
}

#pragma warning disable CA1720 // These enums name types: that is what their members are for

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

    /// <summary>Signed, 64 bits. Also the ticks of dates and times.</summary>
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
