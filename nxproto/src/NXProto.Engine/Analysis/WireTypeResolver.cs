// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NXProto.Core.Models;

namespace NXProto.Engine.Analysis;

/// <summary>
/// Knows how Nalix.Codec writes each C# type.
/// </summary>
public static class WireTypeResolver
{
    /// <summary>
    /// Returns the wire format of <paramref name="type"/>, or null when it has none that can be generated.
    /// </summary>
    public static WireType? Resolve(ContractType type)
    {
        ArgumentNullException.ThrowIfNull(type);
        return type.Arguments.Count switch
        {
            0 => ResolveSimple(type),
            1 when IsSequence(type.FullName) => ResolveSequence(type.Arguments[0]),
            _ => null
        };
    }

    private static WireType? ResolveSimple(ContractType type)
    {
        // Nalix types are matched by their simple name, so that the namespace may differ between versions.
        switch (type.Name)
        {
            case "Bytes16": return new WireType.Opaque(OpaqueKind.Bytes16);
            case "Bytes32": return new WireType.Opaque(OpaqueKind.Bytes32);
            case "Bytes64": return new WireType.Opaque(OpaqueKind.Bytes64);
            case "PacketHeader": return new WireType.Header();
            case "IBufferLease" or "BufferLease": return new WireType.Binary();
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
            "System.Int64" or "System.DateTime" or "System.TimeSpan" or "System.TimeOnly" => new WireType.Scalar(ScalarKind.Int64),
            "System.UInt128" => new WireType.Scalar(ScalarKind.UInt128),
            "System.Int128" => new WireType.Scalar(ScalarKind.Int128),
            "System.Single" => new WireType.Scalar(ScalarKind.Single),
            "System.Double" => new WireType.Scalar(ScalarKind.Double),
            "System.Guid" => new WireType.Opaque(OpaqueKind.Guid),
            "System.Decimal" => new WireType.Opaque(OpaqueKind.Decimal),
            "System.DateTimeOffset" => new WireType.Opaque(OpaqueKind.DateTimeOffset),
            "System.String" => new WireType.Text(),
            _ => null
        };
    }

    private static WireType? ResolveSequence(ContractType element) => Resolve(element) switch
    {
        WireType.Scalar { Kind: ScalarKind.UInt8 } => new WireType.Binary(),
        WireType.Scalar or WireType.Opaque or WireType.Text => new WireType.Sequence(Resolve(element)!),
        _ => null // nested collections and nullable elements
    };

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
