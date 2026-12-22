// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Serialization;
using Nalix.Codec.DataFrames;

namespace Chat.Contracts.Packets;

/// <summary>Asks for old messages. Answered by a stream of <see cref="HistoryItem"/>.</summary>
[Packet]
[GenerateFormatter]
[SerializePackable(SerializeLayout.Explicit)]
public sealed partial class HistoryQuery : PacketBase<HistoryQuery>, IPacketStaticOpcode
{
    /// <inheritdoc/>
    public static ushort StaticOpCode => 0x1004;

    /// <summary>Most messages to return.</summary>
    [SerializeOrder(0)]
    public int Limit { get; set; }

    /// <summary>Only messages older than this; null starts at the newest one.</summary>
    [SerializeOrder(1)]
    public DateTime? Before { get; set; }
}
