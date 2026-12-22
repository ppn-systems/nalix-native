import { CipherSuiteType } from '../../abstractions/security/cipher-suite-type.js';
import { NalixStatus, StatusCode } from '../../abstractions/nalix-status.js';

export const ENVELOPE_MAGIC = 0x584c414e; // "NALX" in LE uint32
export const ENVELOPE_HEADER_SIZE = 12;
export const ENVELOPE_VERSION = 1;
export const CHACHA20_NONCE_SIZE = 12;

/**
 * Nalix 12-byte fixed envelope header for AEAD authenticated encryption.
 * Layout (Little-Endian):
 *   [0..3]  : MAGIC "NALX" (0x584C414E)
 *   [4]     : Version (1)
 *   [5]     : Type (CipherSuiteType)
 *   [6]     : Flags (reserved, 0)
 *   [7]     : NonceLen (12 for ChaCha20-Poly1305, 8 for Salsa20-Poly1305)
 *   [8..11] : Seq (uint32 little-endian)
 */
export class EnvelopeHeader {
  public magic: number;
  public version: number;
  public type: CipherSuiteType;
  public flags: number;
  public nonceLen: number;
  public seq: number;

  constructor(
    version: number = ENVELOPE_VERSION,
    type: CipherSuiteType = CipherSuiteType.Chacha20Poly1305,
    flags: number = 0,
    nonceLen: number = CHACHA20_NONCE_SIZE,
    seq: number = 0
  ) {
    this.magic = ENVELOPE_MAGIC;
    this.version = version & 0xff;
    this.type = type;
    this.flags = flags & 0xff;
    this.nonceLen = nonceLen & 0xff;
    this.seq = seq >>> 0;
  }

  public encode(dst: Uint8Array, offset: number = 0): void {
    if (offset < 0 || dst.length - offset < ENVELOPE_HEADER_SIZE) {
      throw new NalixStatus(StatusCode.RESOURCE_EXHAUSTED, 'Buffer too small for envelope header');
    }
    const view = new DataView(dst.buffer, dst.byteOffset + offset, ENVELOPE_HEADER_SIZE);
    view.setUint32(0, this.magic, true);
    view.setUint8(4, this.version);
    view.setUint8(5, this.type);
    view.setUint8(6, this.flags);
    view.setUint8(7, this.nonceLen);
    view.setUint32(8, this.seq, true);
  }

  public static decode(src: Uint8Array, offset: number = 0): EnvelopeHeader {
    if (offset < 0 || src.length - offset < ENVELOPE_HEADER_SIZE) {
      throw new NalixStatus(StatusCode.OUT_OF_RANGE, 'Source too small for envelope header');
    }
    const view = new DataView(src.buffer, src.byteOffset + offset, ENVELOPE_HEADER_SIZE);
    const magic = view.getUint32(0, true);
    if (magic !== ENVELOPE_MAGIC) {
      throw new NalixStatus(StatusCode.INVALID_ARGUMENT, `Invalid envelope magic: 0x${magic.toString(16)}`);
    }
    const version = view.getUint8(4);
    const type = view.getUint8(5) as CipherSuiteType;
    const flags = view.getUint8(6);
    const nonceLen = view.getUint8(7);
    const seq = view.getUint32(8, true);

    const header = new EnvelopeHeader(version, type, flags, nonceLen, seq);
    header.magic = magic;
    return header;
  }
}
