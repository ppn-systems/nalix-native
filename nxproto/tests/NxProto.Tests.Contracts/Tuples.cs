// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Serialization;
using Nalix.Codec.DataFrames;

namespace NxProto.Tests.Contracts;

#pragma warning disable CS1591, CA1819, CA2227, CA1002 // plain data for tests

/// <summary>Tuples, which are copied from memory or written item by item depending on where they are.</summary>
[Packet]
[GenerateFormatter]
[SerializePackable(SerializeLayout.Explicit)]
public sealed partial class Tuples : PacketBase<Tuples>, IPacketStaticOpcode
{
    public static ushort StaticOpCode => 0x4245;

    [SerializeOrder(0)] public (int, bool) Padded { get; set; }
    [SerializeOrder(1)] public (byte Small, long Large, bool Flag, short Middle, int Number) Mixed { get; set; }
    [SerializeOrder(2)] public (byte, short) Swapped { get; set; }
    [SerializeOrder(3)] public (Guid, byte) WithGuid { get; set; }
    [SerializeOrder(4)] public ((byte, int), long) Inner { get; set; }
    [SerializeOrder(5)] public (int Id, string Name) Named { get; set; }
    [SerializeOrder(6)] public (int, bool)[] Pairs { get; set; } = [];
    [SerializeOrder(7)] public List<(string, int, double)> Triples { get; set; } = [];
    [SerializeOrder(8)] public (int, bool)? Maybe { get; set; }
    [SerializeOrder(9)] public Dictionary<(int, int), string> Cells { get; set; } = [];
    [SerializeOrder(10)] public (string, (int, bool)) Text { get; set; }
    [SerializeOrder(11)] public (int, long) Plain { get; set; }
    [SerializeOrder(12)] public (long, long) Even { get; set; }
    [SerializeOrder(13)] public (float, DateTime, TimeOnly) Times { get; set; }
    [SerializeOrder(14)] public (Tile, byte) WithTile { get; set; }
    [SerializeOrder(15)] public byte Last { get; set; }
}
