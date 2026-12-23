// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Numerics;
using NxProto.Domain.Wire;

namespace NxProto.Domain.Contracts;

/// <summary>
/// Finds out where the parts of a value lie that Nalix copies from memory as it is, padding included.
/// </summary>
internal static class MemoryLayout
{
    /// <summary>Number of items a tuple can hold without a nested one.</summary>
    private const int MaximumItems = 7;

    private const int WordSize = 8;

    /// <summary>
    /// Returns the wire format of a struct or tuple that is copied from memory, or null when it has parts whose layout is
    /// not known, such as a decimal.
    /// </summary>
    public static WireType.Composite? Of(ContractType type) => Measure(type)?.Type as WireType.Composite;

    private static Block? Measure(ContractType type)
    {
        if (type.FullName == ContractType.Tuple)
        {
            return MeasureTuple(type);
        }
        if (type.Memory.Count > 0)
        {
            return MeasureStruct(type);
        }
        return WireTypeMapper.MapSimple(type) switch
        {
            WireType.Scalar scalar => new Block(scalar, scalar.MinimumSize),
            WireType.Enumeration enumeration => new Block(enumeration, enumeration.MinimumSize),
            WireType.Opaque { Kind: OpaqueKind.DateTime } moment => new Block(moment, sizeof(long)),
            WireType.Opaque { Kind: OpaqueKind.Guid } guid => new Block(guid, sizeof(int)),
            WireType.Opaque { Kind: OpaqueKind.Bytes32 } bytes => new Block(bytes, sizeof(long)),
            _ => null // a decimal or DateTimeOffset looks different in memory than on its own
        };
    }

    // Structs keep the order of declaration, each field at a multiple of its alignment.
    private static Block? MeasureStruct(ContractType type)
    {
        List<WireField> fields = [];
        int offset = 0;
        int alignment = 1;
        foreach (ContractMember member in type.Memory)
        {
            if (Measure(member.Type) is not { } block)
            {
                return null;
            }

            int own = Math.Min(block.Alignment, type.Pack);
            alignment = Math.Max(alignment, own);
            offset = Pad(fields, offset, AlignUp(offset, own));
            fields.Add(new WireField(TypeNames.Member(member.Name), block.Type) { Summary = member.Summary });
            offset += block.Type.MinimumSize;
        }

        _ = Pad(fields, offset, AlignUp(offset, alignment));
        return new Block(new WireType.Composite(TypeNames.Of(type), fields) { Summary = type.Summary }, alignment);
    }

    // Tuples have automatic layout. 64-bit .NET puts numbers first, the largest ones in front, then everything else.
    private static Block? MeasureTuple(ContractType type)
    {
        Block?[] items = [.. type.Arguments.Select(Measure)];
        if (items.Length is < 2 or > MaximumItems || items.Contains(null))
        {
            return null;
        }

        List<WireField> fields = [];
        int offset = 0;
        int alignment = 1;
        bool hasNumbers = false;
        foreach ((Block item, int index, bool isNumber) in items
            .Select((item, i) => (Item: item!, Index: i, IsNumber: IsNumber(type.Arguments[i])))
            .OrderBy(i => i.IsNumber ? 0 : 1).ThenByDescending(i => i.IsNumber ? i.Item.Alignment : 0))
        {
            hasNumbers |= isNumber;
            alignment = Math.Max(alignment, item.Alignment);
            offset = Pad(fields, offset, AlignUp(offset, item.Alignment));
            fields.Add(new WireField($"Item{index + 1}", item.Type));
            offset += item.Type.MinimumSize;
        }

        if (hasNumbers || offset <= WordSize)
        {
            alignment = Math.Max(alignment, (int)BitOperations.RoundUpToPowerOf2((uint)Math.Min(offset, WordSize)));
        }
        _ = Pad(fields, offset, AlignUp(offset, alignment));

        string[] names = [.. fields.Select(f => f.Name)];
        bool isPlain = names.SequenceEqual(names.Order(StringComparer.Ordinal)) && !fields.Exists(f => f.IsPadding);
        string name = isPlain ? TypeNames.Of(type) : $"{TypeNames.Of(type)[..^"Tuple".Length]}MemoryTuple";
        return new Block(new WireType.Composite(name, fields), alignment);
    }

    // What C# calls a primitive type, and enums, which .NET treats like the type behind them.
    private static bool IsNumber(ContractType type) => (type.Enumeration?.Underlying ?? type).FullName is "System.Boolean" or "System.Byte" or "System.SByte"
        or "System.Char" or "System.Int16" or "System.UInt16" or "System.Int32" or "System.UInt32" or "System.Int64"
        or "System.UInt64" or "System.Single" or "System.Double";

    private static int Pad(List<WireField> fields, int from, int to)
    {
        if (to > from)
        {
            fields.Add(new WireField("", new WireType.Padding(to - from)));
        }
        return to;
    }

    private static int AlignUp(int offset, int alignment) => (offset + alignment - 1) / alignment * alignment;

    private sealed record Block(WireType Type, int Alignment);
}
