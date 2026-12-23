/**
 * Relative priority levels matching Nalix.Abstractions.Networking.Packets.PacketPriority.
 */
export enum PacketPriority {
  NONE = 0x00,
  LOW = 0x01,
  MEDIUM = 0x02,
  HIGH = 0x03,
  URGENT = 0x04,
}
