// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Collections.Immutable;
using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Primitives;
using Nalix.Abstractions.Serialization;
using Nalix.Codec.DataFrames;

namespace NxProto.Tests.Contracts;

/// <summary>An enum that is not sent as an int.</summary>
public enum Shade : ushort
{
    /// <summary>Nothing set.</summary>
    None = 0,

    /// <summary>A value with two different bytes.</summary>
    Dark = 0x0102
}

/// <summary>A packet with every type the generators support.</summary>
[Packet]
[GenerateFormatter]
[SerializePackable(SerializeLayout.Explicit)]
public sealed partial class AllTypes : PacketBase<AllTypes>, IPacketStaticOpcode
{
    /// <inheritdoc/>
    public static ushort StaticOpCode => 0x4242;

#pragma warning disable CS1591, CA1819 // plain data for tests
    [SerializeOrder(0)] public bool Flag { get; set; }
    [SerializeOrder(1)] public byte U8 { get; set; }
    [SerializeOrder(2)] public sbyte I8 { get; set; }
    [SerializeOrder(3)] public char Letter { get; set; }
    [SerializeOrder(4)] public short I16 { get; set; }
    [SerializeOrder(5)] public ushort U16 { get; set; }
    [SerializeOrder(6)] public int I32 { get; set; }
    [SerializeOrder(7)] public uint U32 { get; set; }
    [SerializeOrder(8)] public long I64 { get; set; }
    [SerializeOrder(9)] public ulong U64 { get; set; }
    [SerializeOrder(10)] public float F32 { get; set; }
    [SerializeOrder(11)] public double F64 { get; set; }
    [SerializeOrder(12)] public Half F16 { get; set; }
    [SerializeOrder(13)] public Int128 I128 { get; set; }
    [SerializeOrder(14)] public UInt128 U128 { get; set; }
    [SerializeOrder(15)] public decimal Money { get; set; }
    [SerializeOrder(16)] public Guid Id { get; set; }
    [SerializeOrder(17)] public DateTime When { get; set; }
    [SerializeOrder(18)] public DateTimeOffset WhenThere { get; set; }
    [SerializeOrder(19)] public TimeSpan Span { get; set; }
    [SerializeOrder(20)] public DateOnly Day { get; set; }
    [SerializeOrder(21)] public TimeOnly Time { get; set; }
    [SerializeOrder(22)] public Shade Shade { get; set; }
    [SerializeOrder(23)] public Bytes32 Key { get; set; }
    [SerializeOrder(24)] public string Text { get; set; } = "";
    [SerializeOrder(25)] public byte[] Raw { get; set; } = [];
    [SerializeOrder(26)] public int? Maybe { get; set; }
    [SerializeOrder(27)] public float? MaybeNot { get; set; }
    [SerializeOrder(28)] public DateTimeOffset? MaybeWhen { get; set; }
    [SerializeOrder(29)] public bool[] Switches { get; set; } = [];
    [SerializeOrder(30)] public int[] Numbers { get; set; } = [];
    [SerializeOrder(31)] public string[] Words { get; set; } = [];
    [SerializeOrder(32)] public Guid[] Ids { get; set; } = [];
    [SerializeOrder(33)] public List<double> Ratios { get; set; } = [];
    [SerializeOrder(34)] public List<DateTimeOffset> Moments { get; set; } = [];
    [SerializeOrder(35)] public HashSet<long> Unique { get; set; } = [];
    [SerializeOrder(36)] public IReadOnlyList<short> View { get; set; } = [];
    [SerializeOrder(37)] public ImmutableArray<uint> Fixed { get; set; } = [];
    [SerializeOrder(38)] public Memory<byte> Block { get; set; }
    [SerializeOrder(39)] public Shade[] Shades { get; set; } = [];
    [SerializeOrder(40)] public decimal[] Prices { get; set; } = [];
    [SerializeOrder(41)] public Int128[] Huge { get; set; } = [];
    [SerializeOrder(42)] public byte Last { get; set; }
#pragma warning restore CS1591, CA1819

    /// <summary>Returns a packet in which no field has its default value, except <see cref="MaybeNot"/>.</summary>
    public static AllTypes Sample()
    {
        DateTimeOffset moment = new(2026, 7, 1, 12, 30, 15, TimeSpan.FromMinutes(-210));
        return new AllTypes
        {
            SequenceId = 0x1234,
            Flag = true,
            U8 = 0xF0,
            I8 = -5,
            Letter = 'é',
            I16 = -1234,
            U16 = 0xBEEF,
            I32 = -123456789,
            U32 = 0xDEADBEEF,
            I64 = -1234567890123456789,
            U64 = 0xFEDCBA9876543210,
            F32 = 1.5f,
            F64 = -2.25,
            F16 = (Half)0.5,
            I128 = -5,
            U128 = new UInt128(1, 2),
            Money = -12.34m,
            Id = new Guid("00112233-4455-6677-8899-aabbccddeeff"),
            When = moment.UtcDateTime,
            WhenThere = moment,
            Span = TimeSpan.FromSeconds(-90),
            Day = new DateOnly(2026, 7, 1),
            Time = new TimeOnly(12, 30),
            Shade = Shade.Dark,
            Key = new Bytes32([.. Enumerable.Range(1, 32).Select(i => (byte)i)]),
            Text = "héllo 🌍",
            Raw = [9, 8, 7],
            Maybe = -7,
            MaybeNot = null,
            MaybeWhen = moment,
            Switches = [true, false, true],
            Numbers = [-1, 2],
            Words = ["one", "", "três"],
            Ids = [new Guid("00112233-4455-6677-8899-aabbccddeeff")],
            Ratios = [0.1, -1e300],
            Moments = [moment, moment.AddTicks(1)],
            Unique = [-9],
            View = [-3, 4],
            Fixed = [0xCAFEBABE],
            Block = new byte[] { 1, 2 },
            Shades = [Shade.Dark, Shade.None],
            Prices = [1.5m],
            Huge = [-1, Int128.MaxValue],
            Last = 0x7E
        };
    }
}
