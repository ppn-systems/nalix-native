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

    /// <summary>A number of which some values have names. Others may occur, too.</summary>
    public sealed record Enumeration(string Name, Scalar Number, IReadOnlyList<WireEnumValue> Values) : WireType
    {
        /// <inheritdoc/>
        public override int MinimumSize => this.Number.MinimumSize;

        /// <summary>Whether values are combined, as those with <see cref="FlagsAttribute"/> are.</summary>
        public bool IsFlags { get; init; }

        /// <summary>What the contract says about it, in one line; empty when it says nothing.</summary>
        public string Summary { get; init; } = "";

        /// <inheritdoc/>
        public bool Equals(Enumeration? other)
            => other is not null && this.Name == other.Name && this.Number == other.Number && this.IsFlags == other.IsFlags
            && this.Summary == other.Summary && this.Values.SequenceEqual(other.Values);

        /// <inheritdoc/>
        public override int GetHashCode() => HashCode.Combine(this.Name, this.Number, this.Values.Count);
    }

    /// <summary>A fixed number of bytes with a meaning of their own.</summary>
    public sealed record Opaque(OpaqueKind Kind) : WireType
    {
        /// <inheritdoc/>
        public override int MinimumSize => this.Kind switch
        {
            OpaqueKind.DateTime => 8,
            OpaqueKind.Guid or OpaqueKind.Decimal or OpaqueKind.DateTimeOffset => 16,
            OpaqueKind.Bytes32 => 32,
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

    /// <summary>Bytes between two values. They are written as zeros and skipped when read.</summary>
    public sealed record Padding(int Size) : WireType
    {
        /// <inheritdoc/>
        public override int MinimumSize => this.Size;
    }

    /// <summary>A presence byte, 0 or 1, and the value only after a 1.</summary>
    public sealed record Nullable(WireType Value) : WireType
    {
        /// <inheritdoc/>
        public override int MinimumSize => 1;

        /// <inheritdoc/>
        public override bool IsVariable => true;
    }

    /// <summary>Several values, one after the other. There is no marker for null.</summary>
    public sealed record Composite(string Name, IReadOnlyList<WireField> Fields) : WireType
    {
        /// <summary>What the contract says about it, in one line; empty when it says nothing.</summary>
        public string Summary { get; init; } = "";

        /// <inheritdoc/>
        public override int MinimumSize => this.Fields.Sum(f => f.Type.MinimumSize);

        /// <inheritdoc/>
        public override bool IsVariable => this.Fields.Any(f => f.Type.IsVariable);

        /// <inheritdoc/>
        public bool Equals(Composite? other)
            => other is not null && this.Name == other.Name && this.Fields.SequenceEqual(other.Fields);

        /// <inheritdoc/>
        public override int GetHashCode() => HashCode.Combine(this.Name, this.Fields.Count);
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

    /// <summary>Count, then that many pairs of a key and its value.</summary>
    public sealed record Map(WireType Key, WireType Value) : Prefixed
    {
        /// <summary>Smallest number of bytes a pair takes.</summary>
        public int EntrySize => this.Key.MinimumSize + this.Value.MinimumSize;
    }

    /// <summary>The types this one is directly made of.</summary>
    public IEnumerable<WireType> Parts => this switch
    {
        Nullable nullable => [nullable.Value],
        Composite composite => composite.Fields.Select(f => f.Type),
        Sequence sequence => [sequence.Element],
        Map map => [map.Key, map.Value],
        _ => []
    };
}
