import { Packet, PacketCreateOptions, PayloadLike } from '../../abstractions/networking/packets/index.js';
import { ControlType, ProtocolReason } from '../../abstractions/networking/protocols/index.js';
import { CipherSuiteType } from '../../abstractions/security/cipher-suite-type.js';
import { NalixStatus, StatusCode } from '../../abstractions/nalix-status.js';
import { createControlPacket } from '../../codec/protocol-frames/control.js';
import { FramePipeline } from '../../codec/transforms/frame-pipeline.js';
import { ChannelConfig } from '../options/channel-config.js';
import { RequestOptions } from '../options/request-options.js';
import { ConnectivityState } from './connectivity-state.js';
import { performHandshake } from './extensions/handshake-extensions.js';
import { rekey, updateCipher } from './extensions/key-rotation-extensions.js';
import { connectWithResume, resumeSession } from './extensions/resume-extensions.js';
import { ping, syncTime } from './extensions/time-sync-extensions.js';
import {
  ConnectWithResumeOptions,
  ConnectWithResumeResult,
  HandshakeOptions,
  HandshakeResult,
  ITransportSession,
  ResumeOptions,
  TimeSyncResult,
} from './i-transport-session.js';
import { InboundFrameHandler } from './internal/inbound-frame-handler.js';
import { PendingRequestManager } from './internal/pending-request-table.js';
import { RequestExecutor } from './internal/request-executor.js';
import {
  ErrorCallback,
  PacketCallback,
  ReadyCallback,
  StateCallback,
  Subscription,
  SubscriptionManager,
} from './internal/session-event-dispatcher.js';
import { SessionState } from './session-state.js';

/**
 * Transport-independent part of a session: it wires the collaborators together and exposes them as one API.
 * A concrete transport provides connect/disconnect/close, `isConnected` and `sendRawFrame`, and feeds every inbound
 * message to `handleInboundFrame`. Counterpart of Nalix.SDK.Transport.TransportSession.
 */
export abstract class TransportSession implements ITransportSession {
  public readonly config: ChannelConfig;
  protected _state: ConnectivityState = ConnectivityState.IDLE;
  protected readonly _sessionState: SessionState;
  protected readonly _subscriptions: SubscriptionManager = new SubscriptionManager();
  protected readonly _pendingRequests: PendingRequestManager = new PendingRequestManager();
  private readonly _inbound: InboundFrameHandler;
  private readonly _requests: RequestExecutor;
  private _sequenceCounter: number = 0;
  private _negotiations: number = 0;

  constructor(config: ChannelConfig, sessionState?: SessionState) {
    this.config = config;
    this._sessionState = sessionState ?? new SessionState();
    this._inbound = new InboundFrameHandler(
      config.maxMessageSize,
      this._sessionState,
      this._pendingRequests,
      this._subscriptions
    );

    const session = this;
    this._requests = new RequestExecutor(
      {
        get isConnected() {
          return session.isConnected;
        },
        defaultTimeoutMs: config.requestTimeoutMs,
        waitUntilReady: (timeoutMs) => this.waitUntilReady(timeoutMs),
        nextSequenceId: () => this.nextSequenceId(),
        encodeFrame: (packet, encrypt) => this.encodeFrame(packet, encrypt),
        writeFrame: (bytes) => this.sendRawFrame(bytes),
      },
      this._pendingRequests
    );
  }

  // ---- Transport contract ------------------------------------------------------------------------------------------

  public abstract get isConnected(): boolean;
  public abstract connect(): Promise<void>;
  public abstract disconnect(): Promise<void>;
  public abstract close(): void;

  /** Hands one encoded frame to the transport. */
  protected abstract sendRawFrame(bytes: Uint8Array): void;

  /**
   * Decodes and dispatches one inbound transport message. Concrete transports call this for every binary message
   * they receive.
   */
  protected handleInboundFrame(buffer: Uint8Array): void {
    const packet = this._inbound.decode(buffer);
    if (packet) {
      this.dispatchInboundPacket(packet);
    }
  }

  /** Routes a decoded packet to the pending request it answers, or to the subscribers. */
  protected dispatchInboundPacket(packet: Packet): void {
    this._inbound.dispatch(packet);
  }

  /**
   * Replaces the transport connection with a fresh one before connectWithResume() falls back to a full handshake.
   * The default closes and reopens; transports override it to swap the socket without the side effects of an
   * intentional disconnect.
   */
  public async reconnectForResumeFallback(): Promise<void> {
    if (this.isConnected) {
      await this.disconnect();
    }
    await this.connect();
  }

  /**
   * Resolves once the session can be used. A transport with auto-reconnect waits for a running recovery here; the
   * default only reports whether the session is connected.
   */
  public async waitUntilReady(_timeoutMs?: number): Promise<void> {
    if (!this.isConnected) {
      throw new NalixStatus(StatusCode.UNAVAILABLE, 'Session is not connected');
    }
  }

  // ---- State -------------------------------------------------------------------------------------------------------

  public get state(): ConnectivityState {
    return this._state;
  }

  public get isEncrypted(): boolean {
    return this._sessionState.encryptionEnabled;
  }

  public get sessionState(): SessionState {
    return this._sessionState;
  }

  public get hasResumeState(): boolean {
    return this._sessionState.canResume;
  }

  /** True while a handshake or resume is running. */
  public get isNegotiating(): boolean {
    return this._negotiations > 0;
  }

  protected setState(newState: ConnectivityState): void {
    if (this._state !== newState) {
      this._state = newState;
      this._subscriptions.dispatchState(newState);
    }
  }

  /** Generates a 16-bit sequence ID (1..65535, wrapping around). */
  public nextSequenceId(): number {
    this._sequenceCounter = (this._sequenceCounter + 1) & 0xffff || 1;
    return this._sequenceCounter;
  }

  /**
   * Issues the next 32-bit envelope sequence number (1..4294967295) for an encrypted frame.
   * Throws RESOURCE_EXHAUSTED instead of wrapping; rekey() resets the counter.
   */
  public nextSeq32(): number {
    return this._sessionState.sendSequence.next();
  }

  /**
   * Restarts the send and receive envelope sequence counters at 0. The SDK does this itself when a handshake or a
   * rekey installs a key; connect() and resume keep the counters.
   */
  public resetSequenceCounters(): void {
    this._sessionState.resetSequenceCounters();
  }

  public setSecret(secret: Uint8Array): void {
    this._sessionState.secret = secret;
    this._sessionState.encryptionEnabled = true;
  }

  public enableEncryption(secret?: Uint8Array): void {
    if (secret) {
      this._sessionState.secret = secret;
    }
    if (!this._sessionState.secret) {
      throw new NalixStatus(StatusCode.FAILED_PRECONDITION, 'Cannot enable encryption without a secret key');
    }
    this._sessionState.encryptionEnabled = true;
  }

  public disableEncryption(): void {
    this._sessionState.encryptionEnabled = false;
  }

  // ---- Subscriptions -----------------------------------------------------------------------------------------------

  public onPacket(callback: PacketCallback): Subscription {
    return this._subscriptions.subscribePacket(callback);
  }

  public onStateChange(callback: StateCallback): Subscription {
    return this._subscriptions.subscribeState(callback);
  }

  /**
   * Subscribes to inbound frames that failed to decrypt, decompress or parse.
   * When the frame's sequence ID is known, the matching pending request is rejected too.
   */
  public onError(callback: ErrorCallback): Subscription {
    return this._subscriptions.subscribeError(callback);
  }

  /** Runs `callback` whenever the session becomes authenticated: after a handshake, a resume or a reconnect. */
  public onReady(callback: ReadyCallback): Subscription {
    return this._subscriptions.subscribeReady(callback);
  }

  public on(opcode: number, callback: PacketCallback): Subscription {
    return this._subscriptions.subscribeOpcode(opcode, callback);
  }

  public once(opcode: number, callback: PacketCallback): Subscription {
    const sub = this.on(opcode, (packet) => {
      sub.unsubscribe();
      callback(packet);
    });
    return sub;
  }

  /** Subscribes to an OpCode and automatically parses incoming payload as JSON. */
  public onJson<T = any>(opcode: number, callback: (data: T, packet: Packet) => void): Subscription {
    return this.on(opcode, (packet) => callback(packet.json<T>(), packet));
  }

  // ---- Sending -----------------------------------------------------------------------------------------------------

  /**
   * Sends a packet and returns its sequence ID. An unset sequence ID is assigned; compression and encryption are
   * applied as configured. `packet` objects are not modified and can be sent again.
   */
  public send(packetOrOpcode: Packet | number, payload?: PayloadLike, options?: PacketCreateOptions): number {
    if (!this.isConnected) {
      throw new NalixStatus(StatusCode.UNAVAILABLE, 'Session is not connected');
    }
    const packet =
      packetOrOpcode instanceof Packet ? packetOrOpcode : Packet.create(packetOrOpcode, payload, options);
    const bytes = this.encodeFrame(packet, options?.encrypt);
    this.sendRawFrame(bytes);
    return bytes[4] | (bytes[5] << 8); // SequenceId as written to the frame header
  }

  /**
   * Sends a packet and awaits the correlated reply, optionally retrying (see RequestOptions).
   * While auto-reconnect is recovering the connection, the request waits for it within its timeout.
   */
  public async request(
    packetOrOpcode: Packet | number,
    payloadOrOptions?: PayloadLike | RequestOptions,
    maybeOptions?: RequestOptions
  ): Promise<Packet> {
    if (packetOrOpcode instanceof Packet) {
      return this._requests.execute(packetOrOpcode, (payloadOrOptions as RequestOptions) ?? {});
    }
    const options = maybeOptions ?? {};
    return this._requests.execute(Packet.create(packetOrOpcode, payloadOrOptions as PayloadLike, options), options);
  }

  public sendJson(opcode: number, data: any, options?: PacketCreateOptions): number {
    return this.send(opcode, data, options);
  }

  /** Sends a request with automatic JSON serialization and parses the JSON reply. */
  public async requestJson<TResponse = any, TRequest = any>(
    opcode: number,
    payload?: TRequest,
    options?: RequestOptions
  ): Promise<TResponse> {
    return (await this.request(opcode, payload as PayloadLike, options)).json<TResponse>();
  }

  /** Sends a SYSTEM_CONTROL frame. Matches ControlExtensions.SendControlAsync in the C# SDK. */
  public sendControl(type: ControlType, reason: ProtocolReason = ProtocolReason.NONE, sequenceId?: number): number {
    return this.send(createControlPacket(type, reason, sequenceId));
  }

  /** Runs the outbound pipeline and returns the bytes to put on the wire. */
  private encodeFrame(packet: Packet, encrypt?: boolean): Uint8Array {
    const bytes = FramePipeline.processOutbound(
      packet,
      this.config,
      this._sessionState,
      () => this.nextSequenceId(),
      () => this.nextSeq32(),
      encrypt
    ).encode();
    if (bytes.length > this.config.maxMessageSize) {
      throw new NalixStatus(
        StatusCode.RESOURCE_EXHAUSTED,
        `Packet size ${bytes.length} exceeds maximum allowed message size ${this.config.maxMessageSize}`
      );
    }
    return bytes;
  }

  // ---- Protocol exchanges ------------------------------------------------------------------------------------------

  /** Measures the network round trip in milliseconds. */
  public ping(timeoutMs: number = 3000): Promise<number> {
    return ping(this, timeoutMs);
  }

  /** Measures round trip and server clock offset in milliseconds. */
  public syncTime(timeoutMs: number = 5000): Promise<TimeSyncResult> {
    return syncTime(this, timeoutMs);
  }

  /** Runs the authenticated X25519 handshake and enables encryption. See ClientHandshake. */
  public async handshake(options?: HandshakeOptions): Promise<HandshakeResult> {
    const result = await this.negotiate(() => performHandshake(this, options));
    this.notifyReady();
    return result;
  }

  /** Resumes the session held in `sessionState`. Returns NONE on success, otherwise why it was not resumed. */
  public async resumeSession(options?: ResumeOptions): Promise<ProtocolReason> {
    const reason = await this.negotiate(() => resumeSession(this, options));
    if (reason === ProtocolReason.NONE) {
      this.notifyReady();
    }
    return reason;
  }

  /** Connects if needed, then resumes the session or falls back to a full handshake when allowed. */
  public connectWithResume(options?: ConnectWithResumeOptions): Promise<ConnectWithResumeResult> {
    return connectWithResume(this, options);
  }

  /** Rotates the session key. See rekey() in key-rotation-extensions for the ordering guarantees. */
  public rekey(timeoutMs: number = 5000): Promise<void> {
    return rekey(this, timeoutMs);
  }

  /** Switches to another authenticated cipher suite (ChaCha20-Poly1305 or Salsa20-Poly1305). */
  public updateCipher(suite: CipherSuiteType, timeoutMs: number = 5000): Promise<void> {
    return updateCipher(this, suite, timeoutMs);
  }

  /** Sends a DISCONNECT control frame, then disconnects. */
  public async disconnectGracefully(reason: ProtocolReason = ProtocolReason.NONE): Promise<void> {
    if (this.isConnected) {
      try {
        this.sendControl(ControlType.DISCONNECT, reason);
      } catch {
        // The frame is a courtesy; disconnect either way.
      }
      await this.disconnect();
    }
  }

  /** Announces that the session is authenticated and usable. */
  protected notifyReady(): void {
    this._subscriptions.dispatchReady();
  }

  private async negotiate<T>(exchange: () => Promise<T>): Promise<T> {
    this._negotiations++;
    try {
      return await exchange();
    } finally {
      this._negotiations--;
    }
  }
}
