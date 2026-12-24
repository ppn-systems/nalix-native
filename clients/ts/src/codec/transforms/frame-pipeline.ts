import { Packet, PacketFlags, PacketHeader, NALIX_HEADER_SIZE } from '../../abstractions/networking/packets/index.js';
import { CipherSuiteType } from '../../abstractions/security/cipher-suite-type.js';
import { ProtocolOpCode } from '../../abstractions/networking/protocols/index.js';
import { NalixStatus, StatusCode } from '../../abstractions/nalix-status.js';
import { FrameCipher } from './frame-cipher.js';
import { LZ4_MAX_ORIGINAL_LENGTH } from '../lz4/lz4-codec.js';
import { FrameCompression } from './frame-compression.js';

/** The part of the channel configuration the outbound pipeline needs. */
export interface FramePipelineOptions {
  readonly compressionEnabled: boolean;
  readonly compressionThreshold: number;
  /** Cipher suite used until the session negotiates one (FrameCipherState.algorithm). */
  readonly algorithm: CipherSuiteType;
}

/** The part of the session state the pipeline reads. SessionState satisfies it. */
export interface FrameCipherState {
  readonly secret: Uint8Array | null;
  readonly encryptionEnabled: boolean;
  readonly algorithm?: CipherSuiteType | null;
}

/**
 * Opcodes that are never encrypted by default:
 * - SESSION_INIT / SESSION_PROOF are handshake frames, sent before the session secret is active.
 * - SESSION_SIGNAL is the resume frame, sent before a secure connection is re-established.
 * Matches the Nalix host, which expects these frames in plaintext.
 */
const PLAINTEXT_BY_DESIGN_OPCODES: ReadonlySet<number> = new Set<number>([
  ProtocolOpCode.SESSION_INIT,
  ProtocolOpCode.SESSION_PROOF,
  ProtocolOpCode.SESSION_SIGNAL,
]);

/**
 * Unifies execution of cryptographic and compression transforms for inbound and outbound frames.
 * Directly mirrors Nalix.Codec.Transforms.FramePipeline.
 */
export class FramePipeline {
  /**
   * Applies outbound transforms and returns the wire packet:
   * 1. Auto-assigns SequenceId (16-bit) if unset.
   * 2. Compresses payload using LZ4 if enabled, threshold met, and worthwhile (>12.5% reduction).
   * 3. Encrypts the payload if encryption is enabled.
   *
   * `packet` itself is left untouched, so the caller can send the same object again (a retry, for example):
   * an unset sequence ID is assigned anew each time, an explicit one is kept.
   */
  public static processOutbound(
    packet: Packet,
    config: FramePipelineOptions,
    state: FrameCipherState,
    nextSeq16: () => number,
    nextSeq32: () => number,
    encrypt?: boolean
  ): Packet {
    return Packet.decode(FramePipeline.encodeOutbound(packet, config, state, nextSeq16, nextSeq32, encrypt));
  }

  /** As processOutbound(), but returns the bytes to put on the wire. */
  public static encodeOutbound(
    packet: Packet,
    config: FramePipelineOptions,
    state: FrameCipherState,
    nextSeq16: () => number,
    nextSeq32: () => number,
    encrypt?: boolean
  ): Uint8Array {
    const header = new PacketHeader(
      packet.header.opcode,
      packet.header.flags,
      packet.header.priority,
      packet.header.sequenceId || nextSeq16()
    );
    const frame = new Packet(header, packet.payload);

    FramePipeline.compressOutbound(frame, config);

    // Once session encryption is enabled, every frame is encrypted (application and control
    // frames alike, e.g. PING/TIMESYNC/REKEY), except the handshake/resume frames that are
    // sent before the secure channel exists. An explicit `encrypt` option always wins.
    if (encrypt ?? (state.encryptionEnabled && !PLAINTEXT_BY_DESIGN_OPCODES.has(header.opcode))) {
      return FramePipeline.encryptOutbound(frame, config, state, nextSeq32);
    }
    return frame.encode();
  }

  private static compressOutbound(frame: Packet, config: FramePipelineOptions): void {
    const size = frame.payload.length;
    if (!config.compressionEnabled || size < config.compressionThreshold || size > LZ4_MAX_ORIGINAL_LENGTH) {
      return;
    }
    const compressed = FrameCompression.compress(frame.payload);
    if (compressed !== null) {
      frame.payload = compressed;
      frame.header.flags |= PacketFlags.COMPRESSED;
    }
  }

  private static encryptOutbound(
    frame: Packet,
    config: FramePipelineOptions,
    state: FrameCipherState,
    nextSeq32: () => number
  ): Uint8Array {
    if (!state.secret) {
      throw new NalixStatus(StatusCode.FAILED_PRECONDITION, 'Encryption requested but no session secret configured');
    }
    // AAD = EnvelopeHeader(12) || Nonce || FrameHeader(6). The frame header is encoded after the sequence id is
    // assigned and the ENCRYPTED flag is set, which is exactly what goes on the wire and what the host authenticates.
    frame.header.flags |= PacketFlags.ENCRYPTED;
    return FrameCipher.encryptFrame(
      FramePipeline.encodeHeader(frame),
      frame.payload,
      state.secret,
      nextSeq32(),
      state.algorithm ?? config.algorithm
    );
  }

  /**
   * Applies inbound transforms in reverse order:
   * 1. Decrypts payload if ENCRYPTED flag is set.
   * 2. Decompresses payload if COMPRESSED flag is set.
   */
  public static processInbound(packet: Packet, state: FrameCipherState): Packet {
    return FramePipeline.processInboundWithSeq(packet, state).packet;
  }

  /**
   * Same as processInbound, and also returns the envelope sequence number of an encrypted frame
   * (undefined for a plaintext frame) so the caller can run the replay check.
   */
  public static processInboundWithSeq(packet: Packet, state: FrameCipherState): { packet: Packet; seq: number | undefined } {
    let payload = packet.payload;
    let flags = packet.header.flags;
    let seq: number | undefined;

    // 1. Decryption (decrypt first)
    if ((flags & PacketFlags.ENCRYPTED) !== 0) {
      if (!state.secret) {
        throw new NalixStatus(StatusCode.UNAUTHENTICATED, 'Received encrypted packet but no session secret configured');
      }

      // Authenticate the frame header as received (ENCRYPTED flag still set).
      const res = FrameCipher.decrypt(payload, state.secret, FramePipeline.encodeHeader(packet));
      payload = res.plaintext;
      seq = res.seq;
      flags &= ~PacketFlags.ENCRYPTED;
    }

    // 2. Decompression (decompress after decryption)
    if ((flags & PacketFlags.COMPRESSED) !== 0) {
      payload = FrameCompression.decompress(payload);
      flags &= ~PacketFlags.COMPRESSED;
    }

    packet.header.flags = flags;
    packet.payload = payload;
    return { packet, seq };
  }

  /** Encodes the 6-byte frame header used as the trailing AAD component. */
  private static encodeHeader(packet: Packet): Uint8Array {
    const buf = new Uint8Array(NALIX_HEADER_SIZE);
    packet.header.encode(buf, 0);
    return buf;
  }
}
