// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Diagnostics.CodeAnalysis;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Serialization;
using Nalix.Codec.DataFrames;
using Nalix.Codec.Serialization;

namespace NxProto.Tests.Contracts;

#pragma warning disable CS1591, CA1000, CA1051, CA1815, CA1819, CA2227, CA1002 // plain data for tests

/// <summary>A class with a formatter.</summary>
[GenerateFormatter]
public sealed partial class Item
{
    public static Item Create() => new();

    [SerializeOrder(1)] public string Name { get; set; } = "";
    [SerializeOrder(0)] public int Id { get; set; }
    [SerializeOrder(2)] public Place Place { get; set; }
}

/// <summary>A struct with a formatter: written without the gaps it has in memory.</summary>
[GenerateFormatter]
[SerializePackable(SerializeLayout.Explicit)]
public partial struct Place
{
    [SerializeOrder(0)] public byte Floor { get; set; }
    [SerializeOrder(1)] public long Room { get; set; }
}

/// <summary>A generic class with a formatter.</summary>
[GenerateFormatter]
public sealed partial class Page<T>
{
    public static Page<T> Create() => new();

    [SerializeOrder(0)] public int Total { get; set; }
    [SerializeOrder(2)] public T? First { get; set; }
    [SerializeOrder(1)] public T[] Items { get; set; } = [];
}

/// <summary>A struct without a formatter: copied from memory, with 3 bytes after the first field and 2 at the end.</summary>
public struct Tile
{
    public byte Kind;
    public int X;
    public short Y;
}

/// <summary>A struct inside a struct, and a property.</summary>
public struct Region
{
    public bool Open { get; set; }
    public Tile Corner;
    public Guid Id;
    public Shade Shade;
}

/// <summary>A struct without gaps.</summary>
[StructLayout(LayoutKind.Sequential, Pack = 1)]
public struct Packed
{
    public byte Kind;
    public double Value;
}

/// <summary>Classes and structs inside a packet.</summary>
[Packet]
[GenerateFormatter]
[SerializePackable(SerializeLayout.Explicit)]
public sealed partial class Structures : PacketBase<Structures>, IPacketStaticOpcode
{
    public static ushort StaticOpCode => 0x4244;

    /// <summary>Lets Nalix write structs without a formatter also inside collections.</summary>
    [ModuleInitializer]
    [SuppressMessage("Usage", "CA2255", Justification = "Has to happen before any packet is used.")]
    internal static void Register()
    {
        FormatterProvider.RegisterAllFormatters<Tile>();
        FormatterProvider.RegisterAllFormatters<Region>();
        FormatterProvider.RegisterAllFormatters<Packed>();
    }

    [SerializeOrder(0)] public Item Item { get; set; } = new();
    [SerializeOrder(1)] public Place Place { get; set; }
    [SerializeOrder(2)] public Item[] Items { get; set; } = [];
    [SerializeOrder(3)] public List<Place> Places { get; set; } = [];
    [SerializeOrder(4)] public Place? MaybePlace { get; set; }
    [SerializeOrder(5)] public Page<Item> Page { get; set; } = new();
    [SerializeOrder(6)] public Page<int> Numbers { get; set; } = new();
    [SerializeOrder(7)] public Dictionary<int, Item> ById { get; set; } = [];
    [SerializeOrder(8)] public Tile Tile { get; set; }
    [SerializeOrder(9)] public Region Region { get; set; }
    [SerializeOrder(10)] public Packed Packed { get; set; }
    [SerializeOrder(11)] public Vector2 Point { get; set; }
    [SerializeOrder(12)] public Vector3 Position { get; set; }
    [SerializeOrder(13)] public Quaternion Rotation { get; set; }
    [SerializeOrder(14)] public Tile[] Tiles { get; set; } = [];
    [SerializeOrder(15)] public List<Region?> Regions { get; set; } = [];
    [SerializeOrder(16)] public Packed? MaybePacked { get; set; }
    [SerializeOrder(17)] public Page<(int, bool)> Pairs { get; set; } = new();
    [SerializeOrder(18)] public (byte, Int128) Wide { get; set; }
    [SerializeOrder(19)] public byte Last { get; set; }
}
