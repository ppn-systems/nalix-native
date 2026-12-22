// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Domain.Wire;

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
        /// <summary>Opcode (2), flags (1), priority (1) and sequence id (2).</summary>
        public const int Size = 6;

        /// <inheritdoc/>
        public override int MinimumSize => Size;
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
