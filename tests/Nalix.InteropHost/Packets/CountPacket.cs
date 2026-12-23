// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Serialization;
using Nalix.Codec.DataFrames;

namespace Nalix.InteropHost.Packets;

/// <summary>
/// As a request, how many of these to stream back; as a reply, which one it is.
/// Payload on the wire: int32 value + bool end of stream.
/// </summary>
[Packet]
[GenerateFormatter]
[SerializePackable(SerializeLayout.Explicit)]
public sealed partial class CountPacket : PacketBase<CountPacket>, IPacketStaticOpcode, IPacketStreamable
{
    /// <summary>The opcode of requests and replies.</summary>
    public static ushort StaticOpCode => 0x7202;

    /// <summary>The number asked for, or the number of this packet from 0.</summary>
    [SerializeOrder(0)]
    public int Value { get; set; }

    /// <summary>Set by the host on the last packet.</summary>
    [SerializeOrder(1)]
    public bool IsEndOfStream { get; set; }
}
