import { NalixStatus, StatusCode } from '../../abstractions/nalix-status.js';
import { LZ4_BLOCK_HEADER_SIZE, LZ4BlockHeader } from '../lz4/lz4-block-header.js';
import { LZ4_MAX_EXPANSION, LZ4_MAX_ORIGINAL_LENGTH, lz4DecodeBlock, lz4EncodeBlock } from '../lz4/lz4-codec.js';

export const MIN_GAIN_SHIFT = 3; // 12.5% compression gain requirement (1 / 2^3)

/**
 * Frame compression engine matching Nalix FrameCompression.
 */
export class FrameCompression {
  /**
   * Determines if compression provides at least 12.5% savings.
   */
  public static isCompressionWorthwhile(compressedLength: number, originalLength: number): boolean {
    return compressedLength <= originalLength - (originalLength >> MIN_GAIN_SHIFT);
  }

  /**
   * Compresses payload into a Nalix LZ4 block:
   * [OriginalLength (4B LE) | CompressedLength (4B LE) | raw LZ4 block]
   * CompressedLength is the total frame section length, including the 8-byte header.
   * Returns null if compression is not worthwhile (incompressible or gain < 12.5%).
   */
  public static compress(payload: Uint8Array): Uint8Array | null {
    if (payload.length === 0) {
      return null;
    }
    if (payload.length > LZ4_MAX_ORIGINAL_LENGTH) {
      throw new NalixStatus(
        StatusCode.RESOURCE_EXHAUSTED,
        `Payload of ${payload.length} bytes exceeds LZ4 OriginalLength limit ${LZ4_MAX_ORIGINAL_LENGTH}`
      );
    }

    const block = lz4EncodeBlock(payload);
    if (!this.isCompressionWorthwhile(block.length, payload.length)) {
      return null;
    }

    const totalLen = block.length + LZ4_BLOCK_HEADER_SIZE;
    const result = new Uint8Array(totalLen);
    new LZ4BlockHeader(payload.length, totalLen).encode(result, 0);
    result.set(block, LZ4_BLOCK_HEADER_SIZE);
    return result;
  }

  /**
   * Decompresses a Nalix LZ4 block:
   * [OriginalLength (4B LE) | CompressedLength (4B LE) | raw LZ4 block]
   *
   * Errors:
   * - INVALID_ARGUMENT: header OriginalLength is non-positive or above LZ4_MAX_ORIGINAL_LENGTH.
   * - DATA_LOSS: CompressedLength does not equal the bytes supplied, the header claims an
   *   implausible expansion, or the block is corrupt or decodes to a size other than OriginalLength.
   */
  public static decompress(src: Uint8Array): Uint8Array {
    if (src.length < LZ4_BLOCK_HEADER_SIZE) {
      throw new NalixStatus(StatusCode.OUT_OF_RANGE, 'Buffer too small for LZ4 header decompression');
    }

    const header = LZ4BlockHeader.decode(src, 0);
    if (header.originalLength <= 0 || header.originalLength > LZ4_MAX_ORIGINAL_LENGTH) {
      throw new NalixStatus(StatusCode.INVALID_ARGUMENT, `Invalid original length in LZ4 header: ${header.originalLength}`);
    }
    if (header.compressedLength !== src.length) {
      throw new NalixStatus(
        StatusCode.DATA_LOSS,
        `LZ4 CompressedLength ${header.compressedLength} does not match frame length ${src.length}`
      );
    }

    const blockLength = src.length - LZ4_BLOCK_HEADER_SIZE;
    if (blockLength === 0 || header.originalLength > blockLength * LZ4_MAX_EXPANSION + 64) {
      throw new NalixStatus(
        StatusCode.DATA_LOSS,
        `LZ4 OriginalLength ${header.originalLength} is implausible for a ${blockLength}-byte block`
      );
    }

    return lz4DecodeBlock(src.subarray(LZ4_BLOCK_HEADER_SIZE), header.originalLength);
  }
}
