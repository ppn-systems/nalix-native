// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Serialization;
using Nalix.Codec.DataFrames;

namespace Chat.Contracts.Packets;

/// <summary>A message, sent by a client and then pushed to every other one.</summary>
[Packet]
[GenerateFormatter]
[SerializePackable(SerializeLayout.Explicit)]
public sealed partial class ChatMessage : PacketBase<ChatMessage>, IPacketStaticOpcode
{
    /// <inheritdoc/>
    public static ushort StaticOpCode => 0x1003;

    /// <summary>Name of the user who wrote it.</summary>
    [SerializeOrder(0)]
    public string Sender { get; set; } = "";

    /// <summary>What the user wrote.</summary>
    [SerializeOrder(1)]
    public string Text { get; set; } = "";

    /// <summary>When it was written, in UTC.</summary>
    [SerializeOrder(2)]
    public DateTime SentAt { get; set; }
}
