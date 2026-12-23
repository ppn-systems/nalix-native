// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Serialization;
using Nalix.Codec.DataFrames;

namespace Chat.Contracts.Packets;

/// <summary>Answers a <see cref="LoginRequest"/>.</summary>
[Packet]
[GenerateFormatter]
[SerializePackable(SerializeLayout.Explicit)]
public sealed partial class LoginReply : PacketBase<LoginReply>, IPacketStaticOpcode
{
    /// <inheritdoc/>
    public static ushort StaticOpCode => 0x1002;

    /// <summary>Whether the user is signed in now, or why not.</summary>
    [SerializeOrder(0)]
    public LoginStatus Status { get; set; }

    /// <summary>Identifies the user from now on. Empty unless accepted.</summary>
    [SerializeOrder(1)]
    public Guid UserId { get; set; }
}
