using Nalix.Abstractions.Networking.Packets;
using Nalix.Abstractions.Security;

namespace InteropHost;

/// <summary>Streams as many <see cref="CountPacket"/> as asked for.</summary>
[PacketHandler("Interop.Count")]
public static class CountHandlers
{
    /// <summary>The host marks the last packet itself.</summary>
    [PacketPermission(PermissionLevel.NONE)]
    [PacketOpcode(0x7202)]
    public static async IAsyncEnumerable<CountPacket> CountAsync(IPacketContext<CountPacket> context)
    {
        ArgumentNullException.ThrowIfNull(context);
        int count = context.Packet.Value;
        for (int i = 0; i < count; i++)
        {
            await Task.Yield();
            yield return new CountPacket { Value = i };
        }
    }
}
