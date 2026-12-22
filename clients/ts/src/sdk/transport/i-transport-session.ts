import { Packet, PacketCreateOptions, PayloadLike } from '../../abstractions/networking/packets/index.js';
import { ControlType, ProtocolReason } from '../../abstractions/networking/protocols/index.js';
import { CipherSuiteType } from '../../abstractions/security/cipher-suite-type.js';
import { ChannelConfig } from '../options/channel-config.js';
import { RequestOptions } from '../options/request-options.js';
import { ConnectivityState } from './connectivity-state.js';
import { ErrorCallback, PacketCallback, ReadyCallback, StateCallback, Subscription } from './internal/session-event-dispatcher.js';
import { SessionState } from './session-state.js';

export interface HandshakeOptions {
  serverPublicKey?: Uint8Array;
  allowTofu?: boolean;
  timeoutMs?: number;
}

export interface HandshakeResult {
  sessionKey: Uint8Array;
  sessionToken: bigint;
  serverPublicKey: Uint8Array;
  serverStaticKey: Uint8Array;
}

export interface ResumeOptions {
  timeoutMs?: number;
}

export interface ConnectWithResumeOptions {
  timeoutMs?: number;
}

export interface ConnectWithResumeResult {
  resumed: boolean;
  reason: ProtocolReason;
}

export interface TimeSyncResult {
  rttMs: number;
  offsetMs: number;
}

/** Connection lifecycle of a session. */
export interface ITransportConnection {
  readonly config: ChannelConfig;
  readonly state: ConnectivityState;
  readonly isConnected: boolean;

  connect(): Promise<void>;
  disconnect(): Promise<void>;
  close(): void;
  reconnectForResumeFallback(): Promise<void>;
  waitUntilReady(timeoutMs?: number): Promise<void>;
}

/** Sending packets and awaiting correlated replies. */
export interface IPacketChannel {
  readonly config: ChannelConfig;
  readonly isConnected: boolean;

  nextSequenceId(): number;
  send(packetOrOpcode: Packet | number, payload?: PayloadLike, options?: PacketCreateOptions): number;
  request(
    packetOrOpcode: Packet | number,
    payloadOrOptions?: PayloadLike | RequestOptions,
    maybeOptions?: RequestOptions
  ): Promise<Packet>;
}

/** Subscribing to what the session receives and to its state. */
export interface ISessionEvents {
  on(opcode: number, callback: PacketCallback): Subscription;
  once(opcode: number, callback: PacketCallback): Subscription;
  onPacket(callback: PacketCallback): Subscription;
  onStateChange(callback: StateCallback): Subscription;
  onError(callback: ErrorCallback): Subscription;
  onReady(callback: ReadyCallback): Subscription;
}

/** The session's cryptographic state. */
export interface ISecureSession {
  readonly sessionState: SessionState;
  readonly isEncrypted: boolean;
  readonly hasResumeState: boolean;

  resetSequenceCounters(): void;
  setSecret(secret: Uint8Array): void;
  enableEncryption(secret?: Uint8Array): void;
  disableEncryption(): void;
}

/** What a protocol exchange (handshake, resume, rekey, ...) needs from a session. */
export type ISecureChannel = IPacketChannel & Pick<ISecureSession, 'sessionState'>;

/**
 * Contract of client-side transport sessions, composed of the narrower contracts above so that code can depend on
 * the part it uses. Matches Nalix.SDK.Transport.ITransportSession and the C# transport extensions.
 */
export interface ITransportSession extends ITransportConnection, IPacketChannel, ISessionEvents, ISecureSession {
  sendJson(opcode: number, data: any, options?: PacketCreateOptions): number;
  requestJson<TResponse = any, TRequest = any>(
    opcode: number,
    payload?: TRequest,
    options?: RequestOptions
  ): Promise<TResponse>;
  onJson<T = any>(opcode: number, callback: (data: T, packet: Packet) => void): Subscription;

  ping(timeoutMs?: number): Promise<number>;
  syncTime(timeoutMs?: number): Promise<TimeSyncResult>;

  handshake(options?: HandshakeOptions): Promise<HandshakeResult>;
  resumeSession(options?: ResumeOptions): Promise<ProtocolReason>;
  connectWithResume(options?: ConnectWithResumeOptions): Promise<ConnectWithResumeResult>;
  rekey(timeoutMs?: number): Promise<void>;
  updateCipher(suite: CipherSuiteType, timeoutMs?: number): Promise<void>;
  disconnectGracefully(reason?: ProtocolReason): Promise<void>;
  sendControl(type: ControlType, reason?: ProtocolReason, sequenceId?: number): number;
}
