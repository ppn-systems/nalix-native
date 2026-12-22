import { NalixStatus, StatusCode } from '../../abstractions/nalix-status.js';

export const LZ4_BLOCK_HEADER_SIZE = 8;

/**
 * LZ4 block header matching Nalix.Codec.LZ4.LZ4BlockHeader.
 * Layout (Little-Endian):
 *   [0..3]: OriginalLength (int32)
 *   [4..7]: CompressedLength (int32, total length including 8-byte header)
 */
export class LZ4BlockHeader {
  public originalLength: number;
  public compressedLength: number;

  constructor(originalLength: number, compressedLength: number) {
    this.originalLength = originalLength;
    this.compressedLength = compressedLength;
  }

  public encode(dst: Uint8Array, offset: number = 0): void {
    if (offset < 0 || dst.length - offset < LZ4_BLOCK_HEADER_SIZE) {
      throw new NalixStatus(StatusCode.RESOURCE_EXHAUSTED, 'Buffer too small for LZ4 block header');
    }
    const view = new DataView(dst.buffer, dst.byteOffset + offset, LZ4_BLOCK_HEADER_SIZE);
    view.setInt32(0, this.originalLength, true);
    view.setInt32(4, this.compressedLength, true);
  }

  public static decode(src: Uint8Array, offset: number = 0): LZ4BlockHeader {
    if (offset < 0 || src.length - offset < LZ4_BLOCK_HEADER_SIZE) {
      throw new NalixStatus(StatusCode.OUT_OF_RANGE, 'Source too small for LZ4 block header');
    }
    const view = new DataView(src.buffer, src.byteOffset + offset, LZ4_BLOCK_HEADER_SIZE);
    const origLen = view.getInt32(0, true);
    const compLen = view.getInt32(4, true);
    return new LZ4BlockHeader(origLen, compLen);
  }
}
