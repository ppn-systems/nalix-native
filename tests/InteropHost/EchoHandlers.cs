using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Security;

namespace InteropHost;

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
        EchoPacket reply = new() { Data = context.Packet.Data };
        await context.Sender.ReplyAsync(reply).ConfigureAwait(false);
    }
}
