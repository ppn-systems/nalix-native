import { NalixStatus, StatusCode } from '../../nalix-status.js';

export const NALIX_HEADER_SIZE = 6;

/**
 * Nalix v14 6-byte wire protocol header.
 * Byte Layout (Little-Endian):
 *   [0..1]: OpCode (uint16)
 *   [2]:    Flags (uint8)
 *   [3]:    Priority (uint8)
 *   [4..5]: SequenceId (uint16)
 */
export class PacketHeader {
  public opcode: number;
  public flags: number;
  public priority: number;
  public sequenceId: number;

  constructor(opcode: number = 0, flags: number = 0, priority: number = 0, sequenceId: number = 0) {
    this.opcode = opcode & 0xffff;
    this.flags = flags & 0xff;
    this.priority = priority & 0xff;
    this.sequenceId = sequenceId & 0xffff;
  }

  public encode(dst: Uint8Array, offset: number = 0): void {
    if (offset < 0 || dst.length - offset < NALIX_HEADER_SIZE) {
      throw new NalixStatus(StatusCode.RESOURCE_EXHAUSTED, 'Destination buffer too small for 6-byte header');
    }
    const view = new DataView(dst.buffer, dst.byteOffset + offset, NALIX_HEADER_SIZE);
    view.setUint16(0, this.opcode, true);
    view.setUint8(2, this.flags);
    view.setUint8(3, this.priority);
    view.setUint16(4, this.sequenceId, true);
  }

  public static decode(src: Uint8Array, offset: number = 0): PacketHeader {
    if (offset < 0 || src.length - offset < NALIX_HEADER_SIZE) {
      throw new NalixStatus(StatusCode.OUT_OF_RANGE, 'Source buffer too small for 6-byte header');
    }
    const view = new DataView(src.buffer, src.byteOffset + offset, NALIX_HEADER_SIZE);
    const opcode = view.getUint16(0, true);
    const flags = view.getUint8(2);
    const priority = view.getUint8(3);
    const sequenceId = view.getUint16(4, true);

    return new PacketHeader(opcode, flags, priority, sequenceId);
  }
}
