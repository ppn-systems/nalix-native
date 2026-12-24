import { Packet, PacketFlags, PacketPriority } from '../../abstractions/networking/packets/index.js';
import { ControlType, ProtocolOpCode } from '../../abstractions/networking/protocols/index.js';

/** Serialized size of a SYSTEM_TIMESYNC payload: Type (uint8) + Timestamp (int64 LE, Unix ms) + MonoTicks (int64 LE). */
export const TIME_SYNC_PAYLOAD_SIZE = 17;

export function createTimeSyncPacket(
  type: ControlType,
  unixTimeMs: number,
  monotonicMs: number,
  sequenceId: number = 0
): Packet {
  const payload = new Uint8Array(TIME_SYNC_PAYLOAD_SIZE);
  const view = new DataView(payload.buffer);
  payload[0] = type;
  view.setBigInt64(1, BigInt(unixTimeMs), true);
  view.setBigInt64(9, BigInt(Math.floor(monotonicMs * 1000)), true);
  return Packet.create(ProtocolOpCode.SYSTEM_TIMESYNC, payload, {
    flags: PacketFlags.SYSTEM,
    priority: PacketPriority.HIGH,
    sequenceId,
  });
}

/** Whether `packet` is a SYSTEM_TIMESYNC frame of `type` with at least `minSize` payload bytes. */
export function isTimeSync(packet: Packet, type: ControlType, minSize: number = 1): boolean {
  return (
    packet.header.opcode === ProtocolOpCode.SYSTEM_TIMESYNC &&
    packet.payload.length >= Math.max(1, minSize) &&
    packet.payload[0] === type
  );
}

/** Reads the Unix time in milliseconds of a SYSTEM_TIMESYNC payload. */
export function readTimeSyncTimestamp(packet: Packet): number {
  const p = packet.payload;
  return Number(new DataView(p.buffer, p.byteOffset, p.byteLength).getBigInt64(1, true));
}
