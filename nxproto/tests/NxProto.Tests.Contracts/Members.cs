// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Serialization;
using Nalix.Codec.DataFrames;

namespace NxProto.Tests.Contracts;

#pragma warning disable CS1591 // plain data for tests

/// <summary>Members that are found by other means than their own attribute.</summary>
public abstract partial class MembersBase<T> : PacketBase<T> where T : MembersBase<T>, IPacket, IPacketStaticOpcode, new()
{
    public int FromBase { get; set; }

    [SerializeOrder(3)] public virtual string Virtual { get; set; } = "";
}

/// <summary>Members with, without and with inherited attributes.</summary>
[Packet]
[GenerateFormatter]
public sealed partial class Members : MembersBase<Members>, IPacketStaticOpcode
{
    [SerializeOrder(1)]
    private ushort _wrapped;

    public static ushort StaticOpCode => 0x4246;

    public byte Plain { get; set; }

    [SerializeOrder(2)] public short Marked { get; set; }

    public ushort Wrapped
    {
        get => _wrapped;
        set => _wrapped = value;
    }

    [SerializeIgnore] public int Ignored { get; set; }

    public override string Virtual { get; set; } = "";

    internal long Internal { get; set; }

    private int Private { get; set; }

    [SerializeOrder(0)] public byte First { get; set; }
}
