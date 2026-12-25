import { NalixStatus, StatusCode } from '../../nalix-status.js';
import { NALIX_HEADER_SIZE, PacketHeader } from './packet-header.js';

export type PayloadLike = Uint8Array | ArrayBuffer | string | Record<string, any> | any[] | object | null | undefined;

export interface PacketCreateOptions {
  flags?: number;
  priority?: number;
  sequenceId?: number;
  encrypt?: boolean;
}

/**
 * A Nalix protocol packet composed of a 6-byte header and a binary payload.
 */
export class Packet {
  public header: PacketHeader;
  public payload: Uint8Array;

  constructor(header: PacketHeader, payload: Uint8Array = new Uint8Array(0)) {
    this.header = header;
    this.payload = payload;
  }

  /** OpCode of this packet. */
  public get opcode(): number {
    return this.header.opcode;
  }
  public set opcode(val: number) {
    this.header.opcode = val;
  }

  /** Correlated sequence ID of this packet. */
  public get sequenceId(): number {
    return this.header.sequenceId;
  }
  public set sequenceId(val: number) {
    this.header.sequenceId = val;
  }

  /** Packet bitwise flags. */
  public get flags(): number {
    return this.header.flags;
  }
  public set flags(val: number) {
    this.header.flags = val;
  }

  /** Priority level of this packet. */
  public get priority(): number {
    return this.header.priority;
  }
  public set priority(val: number) {
    this.header.priority = val;
  }

  /**
   * Helper to decode payload bytes as a UTF-8 string.
   */
  public text(): string {
    return new TextDecoder().decode(this.payload);
  }

  /**
   * Helper to parse payload bytes as JSON.
   */
  public json<T = any>(): T {
    const str = this.text();
    return JSON.parse(str) as T;
  }

  /**
   * Encodes the packet into wire format (6-byte header + binary payload).
   */
  public encode(): Uint8Array {
    const totalLength = NALIX_HEADER_SIZE + this.payload.length;
    const buffer = new Uint8Array(totalLength);
    this.header.encode(buffer, 0);
    if (this.payload.length > 0) {
      buffer.set(this.payload, NALIX_HEADER_SIZE);
    }
    return buffer;
  }

  /**
   * Decodes a binary buffer into a Nalix Packet.
   */
  public static decode(raw: Uint8Array | ArrayBuffer): Packet {
    const bytes = raw instanceof Uint8Array ? raw : new Uint8Array(raw);
    const header = PacketHeader.decode(bytes, 0);
    const payload = bytes.subarray(NALIX_HEADER_SIZE);
    return new Packet(header, payload);
  }

  /**
   * High-level factory method to create a Packet without manual header instantiation.
   * Strings are sent as UTF-8 and buffers and views as their bytes; other objects and arrays are serialized to JSON.
   */
  public static create(opcode: number, payload?: PayloadLike, options?: PacketCreateOptions): Packet {
    let body: Uint8Array;
    if (payload === null || payload === undefined) {
      body = new Uint8Array(0);
    } else if (typeof payload === 'string') {
      body = new TextEncoder().encode(payload);
    } else if (payload instanceof Uint8Array) {
      body = payload;
    } else if (ArrayBuffer.isView(payload)) {
      body = new Uint8Array(payload.buffer, payload.byteOffset, payload.byteLength);
    } else if (payload instanceof ArrayBuffer) {
      body = new Uint8Array(payload);
    } else if (typeof payload === 'object') {
      body = new TextEncoder().encode(JSON.stringify(payload));
    } else {
      throw new NalixStatus(StatusCode.INVALID_ARGUMENT, `A ${typeof payload} is no payload; Packet.fromJson() takes any value`);
    }

    const header = new PacketHeader(
      opcode,
      options?.flags ?? 0,
      options?.priority ?? 0,
      options?.sequenceId ?? 0
    );
    return new Packet(header, body);
  }

  /**
   * Factory method to create a Packet with an explicit JSON-serialized payload.
   */
  public static fromJson(opcode: number, obj: any, options?: PacketCreateOptions): Packet {
    const jsonStr = JSON.stringify(obj);
    return Packet.create(opcode, jsonStr, options);
  }
}
