import {
  Packet,
  PacketCreateOptions,
  PacketMessage,
  PacketOf,
  PacketSource,
  PacketType,
  PayloadLike,
} from '../../abstractions/networking/packets/index.js';
import { ControlType, ProtocolReason } from '../../abstractions/networking/protocols/index.js';
import { CipherSuiteType } from '../../abstractions/security/cipher-suite-type.js';
import { ChannelConfig } from '../options/channel-config.js';
import { RequestOptions } from '../options/request-options.js';
import { RequestOutcome } from '../options/request-outcome.js';
import { ChannelOptions, CollectOptions, CompositeOptions, StreamOptions, WaitOptions } from '../options/stream-options.js';
import { ConnectivityState } from './connectivity-state.js';
import { PacketChannel } from './extensions/channel-extensions.js';
import { StreamItems } from './extensions/stream-extensions.js';
import {
  DisconnectedCallback,
  ErrorCallback,
  PacketCallback,
  ReadyCallback,
  StateCallback,
  Subscription,
} from './internal/session-event-dispatcher.js';
import { SessionState } from './session-state.js';

export interface ConnectOptions {
  /** Gives up with CANCELLED and closes the socket, unless another caller waits for the same connection. */
  signal?: AbortSignal;
}

export interface HandshakeOptions {
  serverPublicKey?: Uint8Array;
  allowTofu?: boolean;
  timeoutMs?: number;
  /** Gives up with CANCELLED. The connection stays open, not authenticated. */
  signal?: AbortSignal;
}

export interface HandshakeResult {
  sessionKey: Uint8Array;
  sessionToken: bigint;
  serverPublicKey: Uint8Array;
  serverStaticKey: Uint8Array;
}

export interface ResumeOptions {
  timeoutMs?: number;
  /** Gives up with CANCELLED. */
  signal?: AbortSignal;
}

export interface ConnectWithResumeOptions {
  /** How long the server may take to answer the resume. */
  timeoutMs?: number;
  /** Gives up with CANCELLED and closes the connection, unless another caller or auto-reconnect waits for it too. */
  signal?: AbortSignal;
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

  connect(options?: ConnectOptions): Promise<void>;
  disconnect(): Promise<void>;
  close(): void;
  reconnectForResumeFallback(options?: ConnectOptions): Promise<void>;
  waitUntilReady(timeoutMs?: number, signal?: AbortSignal): Promise<void>;
}

/** Sending packets and awaiting correlated replies. */
export interface IPacketChannel {
  readonly config: ChannelConfig;
  readonly isConnected: boolean;

  nextSequenceId(): number;
  send(message: Packet | PacketMessage, options?: { encrypt?: boolean }): number;
  send(packetOrOpcode: Packet | number, payload?: PayloadLike, options?: PacketCreateOptions): number;
  request<T>(message: Packet | PacketMessage, reply: PacketType<T>, options?: RequestOptions): Promise<T>;
  request(
    packetOrOpcode: Packet | number,
    payloadOrOptions?: PayloadLike | RequestOptions,
    maybeOptions?: RequestOptions
  ): Promise<Packet>;
}

/** Subscribing to what the session receives and to its state. */
export interface ISessionEvents {
  on(opcode: number, callback: PacketCallback): Subscription;
  on<T>(type: PacketType<T>, callback: (message: T) => void): Subscription;
  once(opcode: number, callback: PacketCallback): Subscription;
  once<T>(type: PacketType<T>, callback: (message: T) => void): Subscription;
  onPacket(callback: PacketCallback): Subscription;
  onStateChange(callback: StateCallback): Subscription;
  onError(callback: ErrorCallback): Subscription;
  onReady(callback: ReadyCallback): Subscription;
  onDisconnected(callback: DisconnectedCallback): Subscription;
}

/** Receiving more than one reply, and pushed packets without callbacks. */
export interface IPacketStreams {
  stream<S extends PacketSource>(request: Packet | PacketMessage, source: S, options?: StreamOptions<PacketOf<S>>): AsyncGenerator<PacketOf<S>, void, void>;
  collectStream<S extends PacketSource>(request: Packet | PacketMessage, source: S, options?: CollectOptions<PacketOf<S>>): Promise<PacketOf<S>[]>;
  requestWithStreams<H, const S extends readonly PacketType<unknown>[]>(
    request: Packet | PacketMessage,
    header: PacketType<H>,
    items: S,
    options?: CompositeOptions
  ): Promise<{ header: H; items: StreamItems<S> }>;
  channel<S extends PacketSource>(source: S, options?: ChannelOptions): PacketChannel<PacketOf<S>>;
  waitFor<S extends PacketSource>(source: S, matches?: (item: PacketOf<S>) => boolean, options?: WaitOptions): Promise<PacketOf<S>>;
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

/** What a protocol exchange (rekey, cipher update, ...) needs from a session. */
export type ISecureChannel = IPacketChannel & Pick<ISecureSession, 'sessionState'>;

/** What a handshake or a resume needs. Unlike application packets, theirs go out before the session is ready. */
export interface INegotiationChannel {
  readonly config: ChannelConfig;
  readonly isConnected: boolean;
  readonly sessionState: SessionState;

  send(packet: Packet, options?: { encrypt?: boolean }): number;
  request(packet: Packet, options?: RequestOptions): Promise<Packet>;
}

/**
 * Contract of client-side transport sessions, composed of the narrower contracts above so that code can depend on
 * the part it uses. Matches Nalix.SDK.Transport.ITransportSession and the C# transport extensions.
 */
export interface ITransportSession 
  extends ITransportConnection,
    IPacketChannel,
    IPacketStreams,
    ISessionEvents,
    ISecureSession {
  tryRequest<T>(
    message: Packet | PacketMessage,
    reply: PacketType<T>,
    options?: RequestOptions
  ): Promise<RequestOutcome<T>>;
  sendJson(opcode: number, data: any, options?: PacketCreateOptions): number;
  requestJson<TResponse = any, TRequest = any>(
    opcode: number,
    payload?: TRequest,
    options?: RequestOptions
  ): Promise<TResponse>;
  onJson<T = any>(opcode: number, callback: (data: T, packet: Packet) => void): Subscription;

  ping(timeoutMs?: number, signal?: AbortSignal): Promise<number>;
  syncTime(timeoutMs?: number, signal?: AbortSignal): Promise<TimeSyncResult>;

  handshake(options?: HandshakeOptions): Promise<HandshakeResult>;
  resumeSession(options?: ResumeOptions): Promise<ProtocolReason>;
  connectWithResume(options?: ConnectWithResumeOptions): Promise<ConnectWithResumeResult>;
  rekey(timeoutMs?: number, signal?: AbortSignal): Promise<void>;
  updateCipher(suite: CipherSuiteType, timeoutMs?: number, signal?: AbortSignal): Promise<void>;
  disconnectGracefully(reason?: ProtocolReason): Promise<void>;
  sendControl(type: ControlType, reason?: ProtocolReason, sequenceId?: number): number;
}
