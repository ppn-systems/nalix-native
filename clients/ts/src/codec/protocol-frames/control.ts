import { Packet, PacketFlags, PacketPriority } from '../../abstractions/networking/packets/index.js';
import { ControlType, ProtocolOpCode, ProtocolReason } from '../../abstractions/networking/protocols/index.js';

/** Serialized size of a SYSTEM_CONTROL payload: Reason (uint16 LE) + Type (uint8). */
export const CONTROL_PAYLOAD_SIZE = 3;

/** A decoded SYSTEM_CONTROL (0x0001) payload. Matches Nalix.Codec.ProtocolFrames.Control. */
export interface ControlMessage {
  type: ControlType;
  reason: ProtocolReason;
}

export function encodeControlPayload(type: ControlType, reason: number = ProtocolReason.NONE): Uint8Array {
  const payload = new Uint8Array(CONTROL_PAYLOAD_SIZE);
  new DataView(payload.buffer).setUint16(0, reason, true);
  payload[2] = type;
  return payload;
}

/** Builds a SYSTEM_CONTROL packet with the flags and priority the Nalix SDK uses for control frames. */
export function createControlPacket(
  type: ControlType,
  reason: number = ProtocolReason.NONE,
  sequenceId: number = 0
): Packet {
  return Packet.create(ProtocolOpCode.SYSTEM_CONTROL, encodeControlPayload(type, reason), {
    flags: PacketFlags.SYSTEM,
    priority: PacketPriority.HIGH,
    sequenceId,
  });
}

/** Reads a SYSTEM_CONTROL packet, or returns null when `packet` is something else or truncated. */
export function tryDecodeControl(packet: Packet): ControlMessage | null {
  const p = packet.payload;
  if (packet.header.opcode !== ProtocolOpCode.SYSTEM_CONTROL || p.length < CONTROL_PAYLOAD_SIZE) {
    return null;
  }
  return { reason: (p[0] | (p[1] << 8)) as ProtocolReason, type: p[2] as ControlType };
}
