// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Collections;
using System.Globalization;
using System.Text;
using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Primitives;
using NxProto.Domain.Wire;

namespace NxProto.Tests.Conformance;

/// <summary>
/// Writes everything a packet holds in one line, as the drivers do in their languages. Numbers are decimal, floating-point
/// numbers are their bits, and what has no counterpart in every language is written in hex.
/// </summary>
/// <param name="hasNull">Whether the language tells null from empty collections and text.</param>
internal sealed class CanonicalText(bool hasNull)
{
    private readonly StringBuilder _text = new();

    /// <summary>Returns the line for a packet.</summary>
    public string Of(object packet, IEnumerable<WireField> fields)
    {
        _ = _text.Clear();
        WriteFields(packet, fields);
        return _text.ToString();
    }

    private void WriteFields(object target, IEnumerable<WireField> fields)
    {
        _ = _text.Append('(');
        foreach (WireField field in fields.Where(f => !f.IsPadding))
        {
            _ = _text.Append(field.Name).Append('=');
            Write(Members.Get(target, field.Name), field.Type);
            _ = _text.Append(';');
        }
        _ = _text.Append(')');
    }

    private void Write(object? value, WireType type)
    {
        switch (type)
        {
            case WireType.Composite composite:
                WriteFields(value!, composite.Fields);
                break;
            case WireType.Nullable nullable when value is not null:
                Write(value, nullable.Value);
                break;
            case WireType.Nullable:
                _ = _text.Append("none");
                break;
            case WireType.Text:
                _ = _text.Append(value is string text ? "x" + Convert.ToHexString(Encoding.UTF8.GetBytes(text)) : hasNull ? "null" : "x");
                break;
            case WireType.Map map:
                WriteItems(value is null ? null : ((IEnumerable)value).Cast<object>(), pair =>
                {
                    Write(Members.Get(pair!, "Key"), map.Key);
                    _ = _text.Append(':');
                    Write(Members.Get(pair!, "Value"), map.Value);
                });
                break;
            case WireType.Binary:
                WriteItems(ItemsOf(value), item => Write(item, new WireType.Scalar(ScalarKind.UInt8)));
                break;
            case WireType.Sequence sequence:
                WriteItems(ItemsOf(value), item => Write(item, sequence.Element));
                break;
            default:
                _ = _text.Append(Simple(value!));
                break;
        }
    }

    private void WriteItems(IEnumerable<object?>? items, Action<object?> write)
    {
        if (items is null && hasNull)
        {
            _ = _text.Append("null");
            return;
        }
        _ = _text.Append('[');
        foreach (object? item in items ?? [])
        {
            write(item);
            _ = _text.Append(',');
        }
        _ = _text.Append(']');
    }

    private static IEnumerable<object?>? ItemsOf(object? collection)
    {
        if (collection is null)
        {
            return null;
        }
        Type type = collection.GetType();
        if (type.Name is "Memory`1" or "ReadOnlyMemory`1")
        {
            return ((Array)type.GetMethod("ToArray")!.Invoke(collection, null)!).Cast<object?>();
        }
        return type.GetProperty("IsDefault")?.GetValue(collection) is true ? null : ((IEnumerable)collection).Cast<object?>();
    }

    private static string Simple(object value) => value switch
    {
        Enum e => Simple(Convert.ChangeType(e, e.GetTypeCode(), CultureInfo.InvariantCulture)),
        bool b => b ? "1" : "0",
        char c => Simple((ushort)c),
        Half h => Simple(BitConverter.HalfToUInt16Bits(h)),
        float f => Simple(BitConverter.SingleToUInt32Bits(f)),
        double d => Simple(BitConverter.DoubleToUInt64Bits(d)),
        Int128 or UInt128 or Bytes32 => Convert.ToHexString(BoxedMemory.Of(value)),
        Guid g => g.ToString(),
        decimal d => Convert.ToHexString([.. decimal.GetBits(d).SelectMany(BitConverter.GetBytes)]),
        DateTime d => Simple(((long)d.Kind << 62) | d.Ticks),
        DateTimeOffset d => string.Create(CultureInfo.InvariantCulture, $"{d.UtcTicks}@{d.TotalOffsetMinutes}"),
        TimeSpan t => Simple(t.Ticks),
        DateOnly d => Simple(d.DayNumber),
        TimeOnly t => Simple(t.Ticks),
        PacketHeader h => string.Create(CultureInfo.InvariantCulture, $"{h.OpCode}/{(byte)h.Flags}/{(byte)h.Priority}/{h.SequenceId}"),
        IFormattable number => number.ToString(null, CultureInfo.InvariantCulture),
        _ => throw new NotSupportedException(value.GetType().ToString())
    };
}
