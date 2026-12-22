// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Serialization;
using Nalix.Codec.DataFrames;

namespace Nalix.InteropHost.Packets;

/// <summary>Carries bytes both ways. Payload on the wire: int32 length + data.</summary>
[Packet]
[GenerateFormatter]
[SerializePackable(SerializeLayout.Explicit)]
public sealed partial class EchoPacket : PacketBase<EchoPacket>, IPacketStaticOpcode
{
    /// <summary>The opcode of requests and replies.</summary>
    public static ushort StaticOpCode => 0x7201;

    /// <summary>The bytes to echo.</summary>
    [SerializeOrder(0)]
    [SerializeDynamicSize(1024 * 1024)]
    public byte[] Data { get; set; } = [];
}
