// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Serialization;
using Nalix.Codec.DataFrames;

namespace Chat.Contracts.Packets;

/// <summary>Signs a user in. Answered by a <see cref="LoginReply"/>.</summary>
[Packet]
[GenerateFormatter]
[SerializePackable(SerializeLayout.Explicit)]
public sealed partial class LoginRequest : PacketBase<LoginRequest>, IPacketStaticOpcode
{
    /// <inheritdoc/>
    public static ushort StaticOpCode => 0x1001;

    /// <summary>Name of the user.</summary>
    [SerializeOrder(0)]
    public string User { get; set; } = "";

    /// <summary>Secret of the user.</summary>
    [SerializeOrder(1)]
    public string Password { get; set; } = "";
}
