// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Collections.Immutable;
using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Serialization;
using Nalix.Codec.DataFrames;

namespace NxProto.Tests.Contracts;

#pragma warning disable CS1591, CA1819, CA2227, CA1002 // plain data for tests

/// <summary>Collections in all shapes, also inside each other.</summary>
[Packet]
[GenerateFormatter]
[SerializePackable(SerializeLayout.Explicit)]
public sealed partial class Collections : PacketBase<Collections>, IPacketStaticOpcode
{
    public static ushort StaticOpCode => 0x4243;

    [SerializeOrder(0)] public Dictionary<int, string> Names { get; set; } = [];
    [SerializeOrder(1)] public Dictionary<string, long> Scores { get; set; } = [];
    [SerializeOrder(2)] public Dictionary<Guid, int[]> Lists { get; set; } = [];
    [SerializeOrder(3)] public Dictionary<byte, Dictionary<string, bool>> Nested { get; set; } = [];
    [SerializeOrder(4)] public Queue<int> Queue { get; set; } = [];
    [SerializeOrder(5)] public Stack<short> Stack { get; set; } = [];
    [SerializeOrder(6)] public ReadOnlyMemory<byte> Bytes { get; set; }
    [SerializeOrder(7)] public Memory<int> Numbers { get; set; }
    [SerializeOrder(8)] public int[][] Rows { get; set; } = [];
    [SerializeOrder(9)] public List<string[]> Table { get; set; } = [];
    [SerializeOrder(10)] public List<List<List<byte>>> Deep { get; set; } = [];
    [SerializeOrder(11)] public int?[] Gaps { get; set; } = [];
    [SerializeOrder(12)] public List<DateTime?> Dates { get; set; } = [];
    [SerializeOrder(13)] public Shade?[] Shades { get; set; } = [];
    [SerializeOrder(14)] public Dictionary<Shade, decimal?> Prices { get; set; } = [];
    [SerializeOrder(15)] public ImmutableArray<string> Words { get; set; } = [];
    [SerializeOrder(16)] public HashSet<string> Tags { get; set; } = [];
    [SerializeOrder(17)] public IReadOnlyList<Half> Halves { get; set; } = [];
    [SerializeOrder(18)] public Dictionary<DateOnly, TimeSpan> Days { get; set; } = [];
    [SerializeOrder(19)] public bool? Known { get; set; }
    [SerializeOrder(20)] public Guid? Owner { get; set; }
    [SerializeOrder(21)] public decimal? Price { get; set; }
    [SerializeOrder(22)] public Int128? Huge { get; set; }
    [SerializeOrder(23)] public Shade? Shade { get; set; }
    [SerializeOrder(25)] public char[] Letters { get; set; } = [];
    [SerializeOrder(26)] public sbyte[] Small { get; set; } = [];
    [SerializeOrder(27)] public byte Last { get; set; }
}
