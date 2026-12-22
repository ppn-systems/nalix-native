// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Security;
using Nalix.InteropHost.Packets;

namespace Nalix.InteropHost.Handlers;

/// <summary>Echoes every <see cref="EchoPacket"/>.</summary>
[PacketHandler("Interop.Echo")]
public static class EchoHandlers
{
    /// <summary>Replies with the bytes received, under the request's sequence id.</summary>
    [PacketPermission(PermissionLevel.NONE)]
    [PacketOpcode(0x7201)]
    public static async ValueTask EchoAsync(IPacketContext<EchoPacket> context)
    {
        ArgumentNullException.ThrowIfNull(context);
        using EchoPacket reply = new() { Data = context.Packet.Data };
        await context.Sender.ReplyAsync(reply).ConfigureAwait(false);
    }
}
