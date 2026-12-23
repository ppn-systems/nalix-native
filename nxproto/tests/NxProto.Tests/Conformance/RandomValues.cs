// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Collections;
using System.Diagnostics.CodeAnalysis;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Primitives;
using NxProto.Domain.Wire;

namespace NxProto.Tests.Conformance;

/// <summary>
/// Makes up values of any type a packet can hold. The same seed gives the same values. Often they are the smallest or
/// largest possible, empty or null, as that is where mistakes hide.
/// </summary>
[SuppressMessage("Security", "CA5394", Justification = "Test data has to be repeatable, not secret.")]
internal sealed class RandomValues(int seed)
{
    private static readonly string[] s_texts = ["", "a", "héllo 🌍", "\0", "line\r\n\t\"quoted\"\\", "\uFEFFmark", "\uFFFD", "漢字", new('x', 300)];

    private readonly Random _random = new(seed);

    /// <summary>Gives every field of <paramref name="target"/> a value.</summary>
    public void Fill(object target, IEnumerable<WireField> fields)
    {
        foreach (WireField field in fields.Where(f => !f.IsPadding))
        {
            if (!field.IsHeader)
            {
                Members.Set(target, field.Name, type => Create(type, field.Type));
                continue;
            }
            Members.Set(target, field.Name, _ => new PacketHeader
            {
                OpCode = ((PacketHeader)Members.Get(target, field.Name)!).OpCode,
                Flags = (PacketFlags)_random.Next(256),
                Priority = (PacketPriority)_random.Next(256),
                SequenceId = (ushort)_random.Next(65536)
            });
        }
    }

    private object? Create(Type type, WireType wire)
    {
        if (type.IsEnum)
        {
            return Enum.ToObject(type, Create(Enum.GetUnderlyingType(type), wire)!);
        }
        switch (wire)
        {
            case WireType.Nullable nullable:
                return Chance(3) ? null : Create(Nullable.GetUnderlyingType(type)!, nullable.Value);
            case WireType.Composite composite:
                object value = Activator.CreateInstance(type)!;
                Fill(value, composite.Fields);
                return value;
            case WireType.Text:
                return Chance(8) ? null : Text();
            case WireType.Map map:
                return Chance(8) ? null : CreateMap(type, map);
            case WireType.Binary:
                return CreateSequence(type, new WireType.Scalar(ScalarKind.UInt8));
            case WireType.Sequence sequence:
                return CreateSequence(type, sequence.Element);
            default:
                return CreateSimple(type);
        }
    }

    private object? CreateMap(Type type, WireType.Map map)
    {
        IDictionary entries = (IDictionary)Activator.CreateInstance(type)!;
        for (int i = Count(); i > 0; i--)
        {
            // Null is no key.
            entries[Create(type.GenericTypeArguments[0], map.Key) ?? ""] = Create(type.GenericTypeArguments[1], map.Value);
        }
        return entries;
    }

    private object? CreateSequence(Type type, WireType element)
    {
        Type itemType = type.IsArray ? type.GetElementType()! : type.GenericTypeArguments[0];
        if (Chance(8))
        {
            return type.IsValueType ? Activator.CreateInstance(type) : null;
        }

        Array items = Array.CreateInstance(itemType, Count());
        for (int i = 0; i < items.Length; i++)
        {
            // A set can hold both null and empty text, which most languages do not tell apart.
            object? item = Create(itemType, element);
            items.SetValue(item is null && type.Name == typeof(HashSet<>).Name ? "" : item, i);
        }
        if (type.IsAssignableFrom(items.GetType()))
        {
            return items;
        }
        return type.Name.StartsWith("ImmutableArray", StringComparison.Ordinal)
            ? typeof(ImmutableCollectionsMarshal).GetMethod(nameof(ImmutableCollectionsMarshal.AsImmutableArray))!
                .MakeGenericMethod(itemType).Invoke(null, [items])
            : Activator.CreateInstance(type, [items]);
    }

    private object CreateSimple(Type type) => Type.GetTypeCode(type) switch
    {
        TypeCode.Boolean => Chance(2),
        TypeCode.Single => Floating(float.MaxValue, float.Epsilon, () => _random.NextSingle()),
        TypeCode.Double => Floating(double.MaxValue, double.Epsilon, _random.NextDouble),
        TypeCode.Decimal => Chance(4) ? decimal.MinValue : new decimal(_random.Next(), _random.Next(), _random.Next(), Chance(2), (byte)_random.Next(29)),
        TypeCode.DateTime => new DateTime(Ticks(DateTime.MaxValue.Ticks), (DateTimeKind)_random.Next(3)),
        _ when type == typeof(DateTimeOffset) => CreateMoment(),
        _ when type == typeof(DateOnly) => DateOnly.FromDayNumber((int)Ticks(DateOnly.MaxValue.DayNumber)),
        _ when type == typeof(TimeOnly) => new TimeOnly(Ticks(TimeOnly.MaxValue.Ticks)),
        _ when type == typeof(Half) => Floating(Half.MaxValue, Half.Epsilon, () => (Half)_random.NextSingle()),
        _ when type == typeof(Bytes32) => new Bytes32(Bytes(32)),
        _ => FromBytes(type)
    };

    private object Floating<T>(T largest, T smallest, Func<T> fraction) where T : System.Numerics.IFloatingPointIeee754<T> => _random.Next(8) switch
    {
        0 => largest,
        1 => -largest,
        2 => smallest,
        3 => T.NegativeZero,
        4 => T.PositiveInfinity,
        5 => T.Zero,
        _ => fraction()
    };

    private DateTimeOffset CreateMoment()
    {
        TimeSpan offset = TimeSpan.FromMinutes(_random.Next(-840, 841));
        long day = TimeSpan.TicksPerDay;
        return new DateTimeOffset(_random.NextInt64(day, DateTime.MaxValue.Ticks - day), offset);
    }

    // Integers and everything else for which any bytes will do.
    private object FromBytes(Type type)
    {
        int size = RuntimeHelpers.SizeOf(type.TypeHandle);
        byte[] bytes = _random.Next(6) switch
        {
            0 => new byte[size],
            1 => [.. Enumerable.Repeat((byte)0xFF, size)],
            2 => [.. Enumerable.Repeat((byte)0xFF, size - 1), 0x7F],
            3 => [.. new byte[size - 1], 0x80],
            _ => Bytes(size)
        };
        object value = Activator.CreateInstance(type)!;
        bytes.CopyTo(BoxedMemory.Of(value));
        return value;
    }

    private byte[] Bytes(int count)
    {
        byte[] bytes = new byte[count];
        _random.NextBytes(bytes);
        return bytes;
    }

    private string Text() => s_texts[_random.Next(s_texts.Length)];

    private long Ticks(long largest) => _random.Next(4) switch
    {
        0 => 0,
        1 => largest,
        _ => _random.NextInt64(largest)
    };

    private int Count() => Chance(20) ? 100 : _random.Next(4);

    private bool Chance(int oneIn) => _random.Next(oneIn) == 0;
}
