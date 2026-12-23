// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Wire;

namespace NxProto.Domain.Contracts;

/// <summary>
/// Knows how Nalix.Codec writes each C# type.
/// </summary>
public static class WireTypeMapper
{
    private const string Nullable = "System.Nullable";
    private const string Dictionary = "System.Collections.Generic.Dictionary";
    private const int MaximumTupleItems = 5;

    /// <summary>Returns the wire format of a member, or null when it has none that can be generated.</summary>
    public static WireType? Map(ContractMember member)
    {
        ArgumentNullException.ThrowIfNull(member);
        return member.IsUnmanaged && member.Type.FullName == ContractType.Tuple ? MemoryLayout.Of(member.Type) : Map(member.Type);
    }

    /// <summary>Returns the wire format of a type that Nalix writes in one piece, or null for all others.</summary>
    internal static WireType? MapSimple(ContractType type)
    {
        if (type.Arguments.Count > 0)
        {
            return null;
        }
        if (type.Enumeration is { } declared)
        {
            // Without names it is no more than its number.
            return MapSimple(declared.Underlying) is not WireType.Scalar number || declared.Values.Count == 0
                ? MapSimple(declared.Underlying)
                : new WireType.Enumeration(type.Name, number, declared.Values) { IsFlags = declared.IsFlags, Summary = type.Summary };
        }

        // Nalix types are matched by their simple name, so that the namespace may differ between versions.
        switch (type.Name)
        {
            case "Bytes32": return new WireType.Opaque(OpaqueKind.Bytes32);
            case "Snowflake": return new WireType.Scalar(ScalarKind.UInt64);
            case "PacketHeader": return new WireType.Header();
            case "BufferLease": return new WireType.Binary();
            default: break;
        }

        return type.FullName switch
        {
            "System.Boolean" => new WireType.Scalar(ScalarKind.Bool),
            "System.Byte" => new WireType.Scalar(ScalarKind.UInt8),
            "System.SByte" => new WireType.Scalar(ScalarKind.Int8),
            "System.UInt16" or "System.Char" or "System.Half" => new WireType.Scalar(ScalarKind.UInt16),
            "System.Int16" => new WireType.Scalar(ScalarKind.Int16),
            "System.UInt32" => new WireType.Scalar(ScalarKind.UInt32),
            "System.Int32" or "System.DateOnly" => new WireType.Scalar(ScalarKind.Int32),
            "System.UInt64" => new WireType.Scalar(ScalarKind.UInt64),
            "System.Int64" or "System.TimeSpan" or "System.TimeOnly" => new WireType.Scalar(ScalarKind.Int64),
            "System.UInt128" => new WireType.Scalar(ScalarKind.UInt128),
            "System.Int128" => new WireType.Scalar(ScalarKind.Int128),
            "System.Single" => new WireType.Scalar(ScalarKind.Single),
            "System.Double" => new WireType.Scalar(ScalarKind.Double),
            "System.DateTime" => new WireType.Opaque(OpaqueKind.DateTime),
            "System.Guid" => new WireType.Opaque(OpaqueKind.Guid),
            "System.Decimal" => new WireType.Opaque(OpaqueKind.Decimal),
            "System.DateTimeOffset" => new WireType.Opaque(OpaqueKind.DateTimeOffset),
            "System.String" => new WireType.Text(),
            _ => null
        };
    }

    /// <summary>Returns the type that is to blame when a member has no wire format: that of the member or one inside it.</summary>
    internal static ContractType FindUnsupported(ContractMember member)
        => member.IsUnmanaged && member.Type.FullName == ContractType.Tuple ? member.Type : FindUnsupported(member.Type);

    private static ContractType FindUnsupported(ContractType type)
        => type.Members.FirstOrDefault(m => Map(m) is null) is { } member ? FindUnsupported(member)
            : type.Arguments.FirstOrDefault(a => Map(a) is null) is { } argument ? FindUnsupported(argument) : type;

    /// <summary>
    /// Returns the wire format of a value that is not a member itself, such as an element, or null when it has none.
    /// </summary>
    public static WireType? Map(ContractType type)
    {
        ArgumentNullException.ThrowIfNull(type);

        if (MapSimple(type) is { } simple)
        {
            return simple;
        }
        if (type.Members.Count > 0)
        {
            return MapStructure(TypeNames.Of(type), type.Members.Select(m => (TypeNames.Member(m.Name), m.Summary, Map(m))), type.Summary);
        }
        if (type.Memory.Count > 0)
        {
            return MemoryLayout.Of(type);
        }

        return type.FullName switch
        {
            Nullable => Map(type.Arguments[0]) is { } value ? new WireType.Nullable(value) : null,
            Dictionary => Map(type.Arguments[0]) is { } key && Map(type.Arguments[1]) is { } value
                ? new WireType.Map(key, value)
                : null,
            ContractType.Tuple when type.Arguments.Count is >= 2 and <= MaximumTupleItems => MapStructure(
                TypeNames.Of(type), type.Arguments.Select((a, i) => ($"Item{i + 1}", "", Map(a)))),
            _ when IsSequence(type.FullName) => Map(type.Arguments[0]) switch
            {
                WireType.Scalar { Kind: ScalarKind.UInt8 } => new WireType.Binary(),
                { } element => new WireType.Sequence(element),
                _ => null
            },
            _ => null
        };
    }

    private static WireType.Composite? MapStructure(
        string name, IEnumerable<(string Name, string Summary, WireType? Type)> parts, string summary = "")
    {
        List<WireField> fields = [];
        foreach ((string part, string about, WireType? type) in parts)
        {
            if (type is null || fields.Exists(f => f.Name == part))
            {
                return null;
            }
            fields.Add(new WireField(part, type) { Summary = about });
        }
        return fields.Count > 0 ? new WireType.Composite(name, fields) { Summary = summary } : null;
    }

    private static bool IsSequence(string fullName) => fullName is ContractType.Array
        or "System.Memory"
        or "System.ReadOnlyMemory"
        or "System.Collections.Generic.List"
        or "System.Collections.Generic.IReadOnlyList"
        or "System.Collections.Generic.HashSet"
        or "System.Collections.Generic.Queue"
        or "System.Collections.Generic.Stack"
        or "System.Collections.Immutable.ImmutableArray";
}
