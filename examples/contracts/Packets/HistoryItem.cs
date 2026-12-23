// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Serialization;
using Nalix.Codec.DataFrames;

namespace Chat.Contracts.Packets;

/// <summary>One message of the past.</summary>
[Packet]
[GenerateFormatter]
[SerializePackable(SerializeLayout.Explicit)]
public sealed partial class HistoryItem : PacketBase<HistoryItem>, IPacketStaticOpcode, IPacketStreamable
{
    /// <inheritdoc/>
    public static ushort StaticOpCode => 0x1005;

    /// <summary>Name of the user who wrote it.</summary>
    [SerializeOrder(0)]
    public string Sender { get; set; } = "";

    /// <summary>What the user wrote.</summary>
    [SerializeOrder(1)]
    public string Text { get; set; } = "";

    /// <summary>When it was written, in UTC.</summary>
    [SerializeOrder(2)]
    public DateTime SentAt { get; set; }

    /// <summary>Topics of the message.</summary>
    [SerializeOrder(3)]
    public string[] Tags { get; set; } = [];

    /// <summary>Set by the host on the last item.</summary>
    [SerializeOrder(4)]
    public bool IsEndOfStream { get; set; }
}
