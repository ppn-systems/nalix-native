// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Serialization;
using Nalix.Codec.DataFrames;

namespace Nalix.InteropHost.Packets;

/// <summary>
/// As a request, how many of these to stream back; as a reply, which one it is.
/// Payload on the wire: int16 value + bool terminator + a zero + bool end of stream. The first four bytes of a packet with a
/// value are the same as those of an int32, which is what the clients read without generated code.
/// </summary>
[Packet]
[GenerateFormatter]
[SerializePackable(SerializeLayout.Explicit)]
public sealed partial class CountPacket : PacketBase<CountPacket>, IPacketStaticOpcode, IPacketStreamable, IPacketStreamTerminator
{
    /// <summary>The opcode of requests and replies.</summary>
    public static ushort StaticOpCode => 0x7202;

    /// <summary>The number asked for, or the number of this packet from 0.</summary>
    [SerializeOrder(0)]
    public short Value { get; set; }

    /// <summary>Whether this is not a number but only the end of a stream that has none.</summary>
    [SerializeOrder(1)]
    public bool IsTerminator { get; set; }

    /// <summary>Always 0.</summary>
    [SerializeOrder(2)]
    public byte Reserved { get; set; }

    /// <summary>Set by the host on the last packet.</summary>
    [SerializeOrder(3)]
    public bool IsEndOfStream { get; set; }
}
