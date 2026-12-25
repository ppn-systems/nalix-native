/** Test doubles shared by the test files: an in-memory wire, a mock Nalix host and a fake WebSocket. */
import assert from 'node:assert/strict';
import { keccak_256 } from '@noble/hashes/sha3.js';
import { x25519 } from '@noble/curves/ed25519.js';
import {
  ChannelConfig,
  ConnectivityState,
  ControlType,
  FrameCipher,
  FramePipeline,
  HandshakeX25519,
  NalixStatus,
  Packet,
  PacketFlags,
  PacketHeader,
  ProtocolOpCode,
  ProtocolReason,
  SessionResumeStage,
  SessionState,
  StatusCode,
  TransportSession,
  computeResumeResponseProof,
  decodePowChallenge,
  encodeResumePayload,
  hasLeadingZeroBits,
} from '../src/index.js';


/** A transport session whose wire is an in-memory array; inbound frames go through the real inbound path. */
export class WireSession extends TransportSession {
  public sent: Uint8Array[] = [];
  public failNextSend = false;
  private _connected = true;

  constructor(options: Record<string, unknown> = {}) {
    super(new ChannelConfig({ url: 'wss://mock.nalix.dev/ws/', ...options }));
    this._state = ConnectivityState.READY;
  }

  public get isConnected(): boolean {
    return this._connected;
  }
  public async connect(): Promise<void> {
    this._connected = true;
  }
  public async disconnect(): Promise<void> {
    this._connected = false;
  }
  public close(): void {
    this._connected = false;
  }

  protected sendRawFrame(bytes: Uint8Array): void {
    if (this.failNextSend) {
      this.failNextSend = false;
      throw new NalixStatus(StatusCode.UNAVAILABLE, 'socket gone');
    }
    this.sent.push(bytes.slice());
  }

  /** Feeds raw bytes as if they came off the socket. */
  public receive(bytes: Uint8Array): void {
    this.handleInboundFrame(bytes);
  }

  public lastSent(): Packet {
    return Packet.decode(this.sent[this.sent.length - 1]);
  }
}

/** Builds an encrypted server frame with an explicit envelope sequence number. */
export function serverFrame(opcode: number, payload: Uint8Array, key: Uint8Array, seq32: number, seq16 = 0): Uint8Array {
  const header = new PacketHeader(opcode, PacketFlags.ENCRYPTED, 0, seq16);
  const aad = new Uint8Array(6);
  header.encode(aad, 0);
  return new Packet(header, FrameCipher.encrypt(payload, key, seq32, undefined, aad)).encode();
}

export function plainFrame(opcode: number, payload: Uint8Array, seq16 = 0): Uint8Array {
  return new Packet(new PacketHeader(opcode, PacketFlags.SYSTEM, 0, seq16), payload).encode();
}

export function controlPayload(type: ControlType, reason: ProtocolReason = ProtocolReason.NONE): Uint8Array {
  const p = new Uint8Array(3);
  new DataView(p.buffer).setUint16(0, reason, true);
  p[2] = type;
  return p;
}

export const tick = () => new Promise((r) => setImmediate(r));

/** Minimal host: handshake (optionally behind proof-of-work) and session resume. */
export class MockHost {
  staticKey = x25519.keygen();
  ephemeral = x25519.keygen();
  nonce = crypto.getRandomValues(new Uint8Array(32));
  sessionKey: Uint8Array | null = null;
  token = 0x1122334455667788n;
  powDifficulty = 0;
  powSolved = false;
  resumeReason: ProtocolReason = ProtocolReason.NONE;
  sendSeq = 0;
  forgeFinishProof = false;
  received: Packet[] = [];
  private client: { pub: Uint8Array; nonce: Uint8Array } | null = null;
  private master: Uint8Array | null = null;
  private transcript: Uint8Array | null = null;

  constructor(private readonly deliver: (bytes: Uint8Array) => void) {}

  /** Takes a frame of the client. The reply goes to `deliver`, by default that of the constructor. */
  onFrame(bytes: Uint8Array, deliver: (bytes: Uint8Array) => void = this.deliver): void {
    const pkt = Packet.decode(bytes);
    if ((pkt.header.flags & PacketFlags.ENCRYPTED) !== 0) {
      const st = new SessionState();
      st.secret = this.sessionKey;
      FramePipeline.processInbound(pkt, st);
    }
    this.received.push(pkt);
    const reply = (opcode: number, payload: Uint8Array, encrypt: boolean) =>
      setTimeout(() => {
        deliver(
          encrypt
            ? serverFrame(opcode, payload, this.sessionKey!, ++this.sendSeq, pkt.header.sequenceId)
            : plainFrame(opcode, payload, pkt.header.sequenceId)
        );
      }, 1);

    switch (pkt.header.opcode) {
      case ProtocolOpCode.SESSION_INIT: {
        if (this.powDifficulty > 0 && !this.powSolved) {
          reply(ProtocolOpCode.SYSTEM_CONTROL, controlPayload(ControlType.ERROR, ProtocolReason.POW_REQUIRED), false);
          return;
        }
        this.client = { pub: pkt.payload.slice(0, 32), nonce: pkt.payload.slice(32, 64) };
        const ee = x25519.getSharedSecret(this.ephemeral.secretKey, this.client.pub);
        const se = x25519.getSharedSecret(this.staticKey.secretKey, this.client.pub);
        this.master = HandshakeX25519.computeMasterSecret(ee, se);
        this.transcript = HandshakeX25519.computeTranscriptHash(this.client.pub, this.client.nonce, this.ephemeral.publicKey, this.nonce);
        const out = new Uint8Array(96);
        out.set(this.ephemeral.publicKey, 0);
        out.set(this.nonce, 32);
        out.set(HandshakeX25519.computeServerProof(this.master, this.transcript), 64);
        reply(ProtocolOpCode.SESSION_CHALLENGE, out, false);
        return;
      }
      case ProtocolOpCode.SYSTEM_CONTROL: {
        if (pkt.payload[2] === ControlType.POW_REQUEST) {
          const ch = new Uint8Array(73);
          ch.set(crypto.getRandomValues(new Uint8Array(32)), 0);
          ch[32] = this.powDifficulty;
          new DataView(ch.buffer).setBigInt64(33, 123456789n, true);
          ch.set(crypto.getRandomValues(new Uint8Array(32)), 41);
          reply(ProtocolOpCode.POW_CHALLENGE, ch, false);
        } else if (pkt.payload[2] === ControlType.PUBLIC_KEY_REQUEST) {
          reply(ProtocolOpCode.SESSION_TOFU, this.staticKey.publicKey, false);
        }
        return;
      }
      case ProtocolOpCode.POW_PROOF: {
        const challenge = decodePowChallenge(pkt.payload.subarray(0, 73));
        const solution = Number(new DataView(pkt.payload.buffer, pkt.payload.byteOffset).getBigInt64(73, true));
        const puzzle = new Uint8Array(49);
        puzzle.set(pkt.payload.subarray(0, 41), 0);
        new DataView(puzzle.buffer).setBigInt64(41, BigInt(solution), true);
        assert.ok(hasLeadingZeroBits(keccak_256(puzzle), challenge.difficulty), 'host verifies the proof-of-work');
        this.powSolved = true;
        return;
      }
      case ProtocolOpCode.SESSION_PROOF: {
        this.sessionKey = HandshakeX25519.deriveSessionKey(this.master!, this.client!.nonce, this.nonce, this.transcript!);
        this.sendSeq = 0; // the host restarts its counters when it installs the key
        const out = new Uint8Array(40);
        out.set(HandshakeX25519.computeServerFinishProof(this.master!, this.transcript!), 0);
        if (this.forgeFinishProof) out[0] ^= 1;
        new DataView(out.buffer).setBigUint64(32, this.token, true);
        reply(ProtocolOpCode.SESSION_ESTABLISHED, out, true);
        return;
      }
      case ProtocolOpCode.SESSION_SIGNAL: {
        // Resume keeps the host's counters (ppn-systems/nalix#479).
        const proof = this.resumeReason === ProtocolReason.NONE ? computeResumeResponseProof(this.sessionKey!, this.token) : new Uint8Array(32);
        reply(ProtocolOpCode.SESSION_SIGNAL, encodeResumePayload(SessionResumeStage.RESPONSE, this.token, this.resumeReason, proof), false);
        return;
      }
    }
  }
}

export class HostedSession extends WireSession {
  host: MockHost;
  constructor(options: Record<string, unknown> = {}) {
    super(options);
    this.host = new MockHost((b) => this.receive(b));
  }
  protected override sendRawFrame(bytes: Uint8Array): void {
    super.sendRawFrame(bytes);
    this.host.onFrame(bytes);
  }
}

export class FakeWs {
  static CONNECTING = 0;
  static OPEN = 1;
  static CLOSING = 2;
  static CLOSED = 3;
  static all: FakeWs[] = [];
  static autoAnswerClose = true;
  readyState = FakeWs.CONNECTING;
  binaryType = 'blob';
  onopen: ((ev: unknown) => void) | null = null;
  onmessage: ((ev: { data: ArrayBuffer }) => void) | null = null;
  onerror: ((ev: unknown) => void) | null = null;
  onclose: ((ev: any) => void) | null = null;
  sent: Uint8Array[] = [];
  closeCalls: Array<{ code?: number; reason?: string }> = [];

  constructor(public url: string) {
    FakeWs.all.push(this);
    setTimeout(() => {
      this.readyState = FakeWs.OPEN;
      this.onopen?.({});
    }, 0);
  }
  send(b: Uint8Array) {
    this.sent.push(new Uint8Array(b));
  }
  close(code?: number, reason?: string) {
    this.closeCalls.push({ code, reason });
    this.readyState = FakeWs.CLOSING;
    if (FakeWs.autoAnswerClose) {
      setTimeout(() => this.serverClose(code ?? 1005, reason ?? '', true), 5);
    }
  }
  /** The peer's close frame arrives (or the connection drops). */
  serverClose(code: number, reason: string, wasClean = true) {
    this.readyState = FakeWs.CLOSED;
    this.onclose?.({ code, reason, wasClean });
  }
  deliver(bytes: Uint8Array) {
    this.onmessage?.({ data: bytes.slice().buffer });
  }
}

export function withFakeWs(run: () => Promise<void>): () => Promise<void> {
  return async () => {
    const original = (globalThis as any).WebSocket;
    (globalThis as any).WebSocket = FakeWs;
    FakeWs.all = [];
    FakeWs.autoAnswerClose = true;
    try {
      await run();
    } finally {
      (globalThis as any).WebSocket = original;
    }
  };
}

/** The opcodes a socket carried, those in plaintext marked with a minus sign. */
export const wire = (socket: FakeWs) =>
  socket.sent.map((bytes) => {
    const { opcode, flags } = Packet.decode(bytes).header;
    return `${flags & PacketFlags.ENCRYPTED ? '' : '-'}${opcode.toString(16)}`;
  });

/**
 * Runs a test with sockets that lead to one host, which echoes application packets it can decrypt. The host does not
 * see a frame for which `onFrame` returns true.
 */
export function withHost(
  run: (host: MockHost, sockets: FakeWs[]) => Promise<void>,
  onFrame?: (socket: FakeWs, opcode: number) => boolean
): () => Promise<void> {
  return withFakeWs(async () => {
    const host = new MockHost((bytes) => FakeWs.all.at(-1)!.deliver(bytes));
    (globalThis as any).WebSocket = class extends FakeWs {
      override send(bytes: Uint8Array) {
        super.send(bytes);
        const { opcode, flags, sequenceId } = Packet.decode(bytes).header;
        if (onFrame?.(this, opcode)) return;
        if (opcode < 0x0100) return host.onFrame(bytes, (reply) => this.deliver(reply));
        assert.ok(flags & PacketFlags.ENCRYPTED, 'application packets must be encrypted');
        const reply = () => serverFrame(opcode, new Uint8Array([7]), host.sessionKey!, ++host.sendSeq, sequenceId);
        setTimeout(() => this.deliver(reply()), 1);
      }
    };
    await run(host, FakeWs.all);
  });
}

/** Runs `action` so many microtasks after the socket has delivered a packet with this opcode. */
export function afterReply(socket: FakeWs, opcode: number, microtasks: number, action: () => void): void {
  const deliver = socket.deliver;
  socket.deliver = async (bytes) => {
    deliver.call(socket, bytes);
    if (Packet.decode(bytes).opcode !== opcode) return;
    for (let i = 0; i < microtasks; i++) await null;
    action();
  };
}

/** For withHost(): closes the socket with this index when it is about to carry a packet with this opcode. */
export const cutAt =
  (index: number, cut: number) =>
  (socket: FakeWs, opcode: number): boolean => {
    if (opcode !== cut || FakeWs.all.indexOf(socket) !== index) return false;
    setTimeout(() => socket.serverClose(1006, '', false), 1);
    return true;
  };
