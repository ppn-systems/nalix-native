import {
  Packet,
  PacketCreateOptions,
  PacketMessage,
  PacketOf,
  PacketSource,
  PacketType,
  PayloadLike,
  isPacketMessage,
  isPacketType,
  readPacket,
  readerOf,
  toPacket,
} from '../../abstractions/networking/packets/index.js';
import { ControlType, ProtocolReason } from '../../abstractions/networking/protocols/index.js';
import { CipherSuiteType } from '../../abstractions/security/cipher-suite-type.js';
import { NalixStatus, StatusCode } from '../../abstractions/nalix-status.js';
import { createControlPacket } from '../../codec/protocol-frames/control.js';
import { FramePipeline } from '../../codec/transforms/frame-pipeline.js';
import { ChannelConfig } from '../options/channel-config.js';
import { RequestOptions } from '../options/request-options.js';
import { RequestOutcome, toOutcome } from '../options/request-outcome.js';
import { ChannelOptions, CollectOptions, CompositeOptions, StreamOptions, WaitOptions } from '../options/stream-options.js';
import { ConnectivityState } from './connectivity-state.js';
import { PacketChannel, RouteHost, openChannel, waitFor } from './extensions/channel-extensions.js';
import { performHandshake } from './extensions/handshake-extensions.js';
import { rekey, updateCipher } from './extensions/key-rotation-extensions.js';
import { connectWithResume, resumeSession } from './extensions/resume-extensions.js';
import { StreamHost, StreamItems, collectStream, requestWithStreams, stream } from './extensions/stream-extensions.js';
import { ping, syncTime } from './extensions/time-sync-extensions.js';
import {
  ConnectOptions,
  ConnectWithResumeOptions,
  ConnectWithResumeResult,
  HandshakeOptions,
  HandshakeResult,
  INegotiationChannel,
  ITransportSession,
  ResumeOptions,
  TimeSyncResult,
} from './i-transport-session.js';
import { onAbort } from './internal/abort.js';
import { InboundFrameHandler } from './internal/inbound-frame-handler.js';
import { PacketRoutes } from './internal/packet-routes.js';
import { PendingRequestManager } from './internal/pending-request-table.js';
import { RequestExecutor } from './internal/request-executor.js';
import {
  DisconnectedCallback,
  ErrorCallback,
  PacketCallback,
  ReadyCallback,
  StateCallback,
  Subscription,
  SubscriptionManager,
} from './internal/session-event-dispatcher.js';
import { SessionState } from './session-state.js';

function readJson<T>(packet: Packet): T {
  try {
    return packet.json<T>();
  } catch (err) {
    throw new NalixStatus(StatusCode.DATA_LOSS, `Opcode 0x${packet.opcode.toString(16)} carries no JSON: ${(err as Error).message}`);
  }
}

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
  private readonly _routes: PacketRoutes = new PacketRoutes();
  private readonly _streamHost: StreamHost & RouteHost;
  private readonly _negotiationChannel: INegotiationChannel;
  private readonly _inbound: InboundFrameHandler;
  private readonly _requests: RequestExecutor;
  // Told when the connection ends, because there is work that waits for no answer.
  private readonly _handshakes: Set<(status: NalixStatus) => void> = new Set();
  private _sequenceCounter: number = 0;
  private _negotiations: number = 0;
  private _requiresAuthentication: boolean = false;

  constructor(config: ChannelConfig, sessionState?: SessionState) {
    this.config = config;
    this._sessionState = sessionState ?? new SessionState();
    this._inbound = new InboundFrameHandler(
      config.maxMessageSize,
      this._sessionState,
      this._pendingRequests,
      this._routes,
      this._subscriptions
    );

    const session = this;
    this._requests = new RequestExecutor(
      {
        get isReady() {
          return session.isReady;
        },
        defaultTimeoutMs: config.requestTimeoutMs,
        waitUntilReady: (timeoutMs, signal) => this.waitUntilReady(timeoutMs, signal),
        nextSequenceId: () => this.nextSequenceId(),
        encodeFrame: (packet, encrypt) => this.encodeFrame(packet, encrypt),
        writeFrame: (bytes) => this.sendRawFrame(bytes),
      },
      this._pendingRequests
    );
    this._streamHost = {
      get isConnected() {
        return session.isConnected;
      },
      routes: this._routes,
      requestTimeoutMs: config.requestTimeoutMs,
      reportError: (error) => this._subscriptions.dispatchError(error),
      waitUntilReady: async (timeoutMs, signal) => {
        if (!this.isReady) {
          await this.waitUntilReady(timeoutMs, signal);
        }
      },
      nextSequenceId: () => this.nextSequenceId(),
      send: (packet, encrypt) => void this.send(packet, { encrypt }),
    };
    this._negotiationChannel = {
      config,
      sessionState: this._sessionState,
      get isConnected() {
        return session.isConnected;
      },
      send: (packet, options) => this.write(packet, options?.encrypt),
      request: (packet, options = {}) => this._requests.execute(packet, options, { negotiating: true }),
    };
  }

  // ---- Transport contract ------------------------------------------------------------------------------------------

  public abstract get isConnected(): boolean;
  public abstract connect(options?: ConnectOptions): Promise<void>;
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
  public async reconnectForResumeFallback(options?: ConnectOptions): Promise<void> {
    if (this.isConnected) {
      await this.disconnect();
    }
    await this.connect(options);
  }

  /**
   * Resolves once the session can be used. A transport with auto-reconnect waits for a running recovery here; the
   * default only reports whether the session is connected.
   */
  public async waitUntilReady(_timeoutMs?: number, _signal?: AbortSignal): Promise<void> {
    this.requireReady();
  }

  /**
   * Whether application packets can be sent. A transport that authenticates a reopened connection again holds them
   * back until it has: the server could not read them, or they would go out unencrypted.
   */
  protected get isReady(): boolean {
    return this.isConnected;
  }

  private requireReady(): void {
    if (!this.isReady) {
      throw new NalixStatus(
        StatusCode.UNAVAILABLE,
        this.isConnected ? 'Session is not authenticated yet' : 'Session is not connected'
      );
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

  /**
   * Whether this session is meant to be authenticated. Not told by the key alone: a handshake that fails halfway
   * leaves none.
   */
  protected get isSecureSession(): boolean {
    return this._requiresAuthentication || this.isEncrypted || this.hasResumeState;
  }

  protected requireAuthentication(): void {
    this._requiresAuthentication = true;
  }

  protected setState(newState: ConnectivityState): void {
    if (this._state !== newState) {
      this._state = newState;
      this._subscriptions.dispatchState(newState);
    }
  }

  /** Fails every request, stream, channel and waitFor() of a connection that ended. */
  protected failInFlight(status: NalixStatus): void {
    this.failExchanges(status);
    this._routes.failAll(status);
  }

  /** Fails what waits for an answer on a connection that is being replaced. Channels and waitFor() go on. */
  protected failRequests(status: NalixStatus): void {
    this.failExchanges(status);
    this._routes.failRequests(status);
  }

  private failExchanges(status: NalixStatus): void {
    this._pendingRequests.drain(status);
    this._handshakes.forEach((fail) => fail(status));
  }

  /** Fails the requests that are waiting to retry. */
  protected cancelRetries(status: NalixStatus): void {
    this._requests.cancelRetries(status);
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

  /** Subscribes to the connection state. READY means that the connection is open; onReady() that it is authenticated. */
  public onStateChange(callback: StateCallback): Subscription {
    return this._subscriptions.subscribeState(callback);
  }

  /**
   * Subscribes to inbound frames that failed to decrypt, decompress or parse.
   * When the frame's sequence ID is known, the matching pending request is rejected too.
   * Also told when auto-reconnect gives up.
   */
  public onError(callback: ErrorCallback): Subscription {
    return this._subscriptions.subscribeError(callback);
  }

  /** Runs `callback` whenever the session becomes authenticated: after a handshake, a resume or a reconnect. */
  public onReady(callback: ReadyCallback): Subscription {
    return this._subscriptions.subscribeReady(callback);
  }

  /** Runs `callback` once for every connection that ended, with the reason: CANCELLED when it was asked for. */
  public onDisconnected(callback: DisconnectedCallback): Subscription {
    return this._subscriptions.subscribeDisconnected(callback);
  }

  /**
   * Subscribes to packets that answer no request, by opcode or by packet class. A packet its class cannot decode
   * goes to `onError`.
   */
  public on(opcode: number, callback: PacketCallback): Subscription;
  public on<T>(type: PacketType<T>, callback: (message: T) => void): Subscription;
  public on<T>(source: number | PacketType<T>, callback: PacketCallback | ((message: T) => void)): Subscription {
    if (typeof source === 'number') {
      return this._subscriptions.subscribeOpcode(source, callback as PacketCallback);
    }
    const type = readerOf(source);
    return this._subscriptions.subscribeOpcode(type.OPCODE, (packet) => {
      let message: T;
      try {
        message = readPacket(type, packet);
      } catch (err) {
        this._subscriptions.dispatchError(err as NalixStatus);
        return;
      }
      (callback as (message: T) => void)(message);
    });
  }

  /** As on(), for the next packet only. */
  public once(opcode: number, callback: PacketCallback): Subscription;
  public once<T>(type: PacketType<T>, callback: (message: T) => void): Subscription;
  public once<T>(source: number | PacketType<T>, callback: PacketCallback | ((message: T) => void)): Subscription {
    const sub = this.on(source as PacketType<unknown>, (message) => {
      sub.unsubscribe();
      (callback as (message: unknown) => void)(message);
    });
    return sub;
  }

  /** Queues pushed packets for `for await`. See PacketChannel. */
  public channel<S extends PacketSource>(source: S, options?: ChannelOptions): PacketChannel<PacketOf<S>> {
    return openChannel(this._streamHost, source, options);
  }

  /**
   * Waits for a pushed packet. One that arrives before the call is missed; use a channel() opened beforehand if that
   * can happen.
   */
  public waitFor<S extends PacketSource>(
    source: S,
    matches: (item: PacketOf<S>) => boolean = () => true,
    options?: WaitOptions
  ): Promise<PacketOf<S>> {
    return waitFor(this._streamHost, source, matches, options);
  }

  /** Subscribes to an OpCode and parses the payloads as JSON. One that is no JSON goes to `onError`. */
  public onJson<T = any>(opcode: number, callback: (data: T, packet: Packet) => void): Subscription {
    return this.on(opcode, (packet) => {
      let data: T;
      try {
        data = readJson<T>(packet);
      } catch (err) {
        this._subscriptions.dispatchError(err as NalixStatus);
        return;
      }
      callback(data, packet);
    });
  }

  // ---- Sending -----------------------------------------------------------------------------------------------------

  /**
   * Sends a packet and returns its sequence ID. An unset sequence ID is assigned; compression and encryption are
   * applied as configured. `packet` objects are not modified and can be sent again.
   */
  public send(message: Packet | PacketMessage, options?: { encrypt?: boolean }): number;
  public send(packetOrOpcode: Packet | number, payload?: PayloadLike, options?: PacketCreateOptions): number;
  public send(
    target: Packet | PacketMessage | number,
    payloadOrOptions?: PayloadLike,
    maybeOptions?: PacketCreateOptions
  ): number {
    this.requireReady();
    const isOpcode = typeof target === 'number';
    const packet = isOpcode ? Packet.create(target, payloadOrOptions, maybeOptions) : toPacket(target);
    const options = isOpcode ? maybeOptions : (maybeOptions ?? (payloadOrOptions as PacketCreateOptions | undefined));
    return this.write(packet, options?.encrypt);
  }

  private write(packet: Packet, encrypt: boolean | undefined): number {
    const bytes = this.encodeFrame(packet, encrypt);
    this.sendRawFrame(bytes);
    return bytes[4] | (bytes[5] << 8); // SequenceId as written to the frame header
  }

  /**
   * Sends a packet and awaits the correlated reply, optionally retrying (see RequestOptions).
   * While auto-reconnect is recovering the connection, the request waits for it within its timeout.
   *
   * With packet classes, the reply is the first packet of that class with the request's sequence ID:
   *
   * @example
   * const reply = await session.request(login, LoginReply);
   */
  public request<T>(message: Packet | PacketMessage, reply: PacketType<T>, options?: RequestOptions): Promise<T>;
  public request(
    packetOrOpcode: Packet | number,
    payloadOrOptions?: PayloadLike | RequestOptions,
    maybeOptions?: RequestOptions
  ): Promise<Packet>;
  public async request(
    target: Packet | PacketMessage | number,
    second?: PayloadLike | RequestOptions | PacketType<unknown>,
    options: RequestOptions = {}
  ): Promise<unknown> {
    if (typeof target === 'number') {
      return this._requests.execute(Packet.create(target, second as PayloadLike, options), options);
    }
    if (isPacketType(second)) {
      return this.requestMessage(toPacket(target), second, options);
    }
    if (!(target instanceof Packet) && isPacketMessage(target)) {
      throw new NalixStatus(StatusCode.INVALID_ARGUMENT, 'Pass the packet class of the reply');
    }
    return this._requests.execute(target as Packet, (second as RequestOptions) ?? {});
  }

  /** request() that returns failures instead of throwing them. Matches TryRequestAsync in the C# SDK. */
  public tryRequest<T>(
    message: Packet | PacketMessage,
    reply: PacketType<T>,
    options?: RequestOptions
  ): Promise<RequestOutcome<T>> {
    return toOutcome(this.request(message, reply, options));
  }

  private async requestMessage<T>(packet: Packet, reply: PacketType<T>, options: RequestOptions): Promise<T> {
    return readPacket(reply, await this._requests.execute(packet, options, { replyOpcode: reply.OPCODE }));
  }

  /**
   * Sends a request that many packets answer and yields them up to the one whose `isEndOfStream` is set:
   *
   * @example
   * for await (const item of session.stream(query, ResultItem)) { ... }
   *
   * The request is sent when the first item is asked for. Leaving the loop early is fine.
   */
  public stream<S extends PacketSource>(
    request: Packet | PacketMessage,
    source: S,
    options?: StreamOptions<PacketOf<S>>
  ): AsyncGenerator<PacketOf<S>, void, void> {
    return stream(this._streamHost, request, source, options);
  }

  /** Receives a whole stream and asks again when it did not complete in time. For requests that may be repeated. */
  public collectStream<S extends PacketSource>(
    request: Packet | PacketMessage,
    source: S,
    options?: CollectOptions<PacketOf<S>>
  ): Promise<PacketOf<S>[]> {
    return collectStream(this._streamHost, request, source, options);
  }

  /**
   * Sends a request that is answered by a header and one stream per packet class:
   *
   * @example
   * const { header, items: [entries, notes] } = await session.requestWithStreams(open, Summary, [Entry, Note]);
   */
  public requestWithStreams<H, const S extends readonly PacketType<unknown>[]>(
    request: Packet | PacketMessage,
    header: PacketType<H>,
    items: S,
    options?: CompositeOptions
  ): Promise<{ header: H; items: StreamItems<S> }> {
    return requestWithStreams(this._streamHost, request, header, items, options);
  }

  /** Sends any JSON value, encoded as JSON. Left out (undefined), the payload is empty. */
  public sendJson(opcode: number, data: any, options?: PacketCreateOptions): number {
    return this.send(Packet.fromJson(opcode, data, options), options);
  }

  /** Sends a request with a JSON payload and parses the JSON reply. A reply that is no JSON rejects with DATA_LOSS. */
  public async requestJson<TResponse = any, TRequest = any>(
    opcode: number,
    payload?: TRequest,
    options?: RequestOptions
  ): Promise<TResponse> {
    return readJson<TResponse>(await this.request(Packet.fromJson(opcode, payload, options), options));
  }

  /** Sends a SYSTEM_CONTROL frame. Matches ControlExtensions.SendControlAsync in the C# SDK. */
  public sendControl(type: ControlType, reason: ProtocolReason = ProtocolReason.NONE, sequenceId?: number): number {
    return this.send(createControlPacket(type, reason, sequenceId));
  }

  /** Runs the outbound pipeline and returns the bytes to put on the wire. */
  private encodeFrame(packet: Packet, encrypt?: boolean): Uint8Array {
    const bytes = FramePipeline.encodeOutbound(
      packet,
      this.config,
      this._sessionState,
      () => this.nextSequenceId(),
      () => this.nextSeq32(),
      encrypt
    );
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
  public ping(timeoutMs: number = 3000, signal?: AbortSignal): Promise<number> {
    return ping(this, timeoutMs, signal);
  }

  /** Measures round trip and server clock offset in milliseconds. */
  public syncTime(timeoutMs: number = 5000, signal?: AbortSignal): Promise<TimeSyncResult> {
    return syncTime(this, timeoutMs, signal);
  }

  /** Runs the authenticated X25519 handshake and enables encryption. See ClientHandshake. */
  public async handshake(options?: HandshakeOptions): Promise<HandshakeResult> {
    const run = (signal: AbortSignal) => performHandshake(this._negotiationChannel, { ...options, signal });
    const result = await this.negotiate(() => this.whileConnected(options?.signal, run));
    this.notifyReady();
    return result;
  }

  /** Resumes the session held in `sessionState`. Returns NONE on success, otherwise why it was not resumed. */
  public async resumeSession(options?: ResumeOptions): Promise<ProtocolReason> {
    const reason = await this.negotiate(() => resumeSession(this._negotiationChannel, options));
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
  public rekey(timeoutMs: number = 5000, signal?: AbortSignal): Promise<void> {
    return rekey(this, timeoutMs, signal);
  }

  /** Switches to another authenticated cipher suite (ChaCha20-Poly1305 or Salsa20-Poly1305). */
  public updateCipher(suite: CipherSuiteType, timeoutMs: number = 5000, signal?: AbortSignal): Promise<void> {
    return updateCipher(this, suite, timeoutMs, signal);
  }

  /** Sends a DISCONNECT control frame if the session is connected, then disconnects. This stops auto-reconnect too. */
  public async disconnectGracefully(reason: ProtocolReason = ProtocolReason.NONE): Promise<void> {
    if (this.isConnected) {
      try {
        this.sendControl(ControlType.DISCONNECT, reason);
      } catch {
        // The frame is a courtesy; disconnect either way.
      }
    }
    await this.disconnect();
  }

  /** Announces that the session is authenticated and usable. */
  protected notifyReady(): void {
    this._subscriptions.dispatchReady();
  }

  /**
   * Runs `work` with a signal that is aborted when `signal` is or when the connection ends, whose reason is then the
   * failure. A proof of work would go on without this, and the rest of a handshake has no place on the next connection.
   */
  private async whileConnected<T>(
    signal: AbortSignal | undefined,
    work: (signal: AbortSignal) => Promise<T>
  ): Promise<T> {
    const stop = new AbortController();
    const stopListening = onAbort(signal, () => stop.abort());
    let lost: NalixStatus | null = null;
    const fail = (status: NalixStatus) => {
      lost = status;
      stop.abort();
    };
    this._handshakes.add(fail);
    try {
      return await work(stop.signal);
    } catch (err) {
      throw lost ?? err;
    } finally {
      this._handshakes.delete(fail);
      stopListening();
    }
  }

  private async negotiate<T>(exchange: () => Promise<T>): Promise<T> {
    this.requireAuthentication();
    this._negotiations++;
    try {
      return await exchange();
    } finally {
      this._negotiations--;
    }
  }
}
