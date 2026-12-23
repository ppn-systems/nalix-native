// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Diagnostics.CodeAnalysis;
using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Serialization;
using Nalix.Codec.DataFrames;

namespace NxProto.Tests.Contracts;

#pragma warning disable CS1591, CA1008, CA1027, CA1028, CA1069, CA1711, CA1712, CA1720, CA1819, CA2217 // plain data for tests

/// <summary>
/// Ends a comment: */ Starts one: /* Ends in a backslash: \
/// </summary>
public enum Mood : sbyte
{
    /// <summary>See <see cref="Good"/>, <c>*/</c> &amp; "quotes" {0} ${1} `tick`.</summary>
    Bad = -128,
    Good = 127,
    Fine = 127
}

/// <summary>Values that can be combined.</summary>
[Flags]
public enum Rights : uint
{
    None = 0,
    Read = 1,
    Write = 2,
    ReadWrite = Read | Write,
    Admin = 0x8000_0000
}

public enum Large : ulong
{
    class_ = 1,
    @class = 2,
    HTTPPort = ulong.MaxValue
}

public enum Signed : long
{
    Smallest = long.MinValue,
    Self = 0
}

public enum Smallest
{
    Value = int.MinValue
}

/// <summary>Has a name that generated code uses itself.</summary>
public enum Header : byte
{
    A = 1
}

public enum Nameless : byte;

/// <summary>Enums of every kind.</summary>
[Packet]
[GenerateFormatter]
[SerializePackable(SerializeLayout.Explicit)]
[SuppressMessage("Naming", "CA1721", Justification = "Test data.")]
public sealed partial class Enumerations : PacketBase<Enumerations>, IPacketStaticOpcode
{
    public static ushort StaticOpCode => 0x4247;

    /// <summary>Ends a comment: */ and starts one: /* \</summary>
    [SerializeOrder(0)] public Mood Mood { get; set; }
    [SerializeOrder(1)] public Rights Rights { get; set; }
    [SerializeOrder(2)] public Large Large { get; set; }
    [SerializeOrder(3)] public Signed Signed { get; set; }
    [SerializeOrder(4)] public Smallest Smallest { get; set; }
    [SerializeOrder(5)] public Header Kind { get; set; }
    [SerializeOrder(6)] public Nameless Nameless { get; set; }
    [SerializeOrder(7)] public Header[] Kinds { get; set; } = [];
    [SerializeOrder(8)] public Nameless[] Bytes { get; set; } = [];
    [SerializeOrder(9)] public Dictionary<Large, Signed?> Map { get; set; } = [];
    [SerializeOrder(10)] public (Mood, long, Rights) Memory { get; set; }
    [SerializeOrder(11)] public PacketPriority Foreign { get; set; }
    [SerializeOrder(12)] public Dictionary<Guid, DateTime> Moments { get; set; } = [];
    [SerializeOrder(13)] public List<DateTimeOffset?> Zoned { get; set; } = [];
    [SerializeOrder(14)] public byte Last { get; set; }
}
