import { NalixStatus, StatusCode } from '../../abstractions/nalix-status.js';
import { ProtocolReason } from '../../abstractions/networking/protocols/index.js';
import { ChannelConfig, ChannelConfigOptions } from '../options/channel-config.js';
import { ConnectivityState } from './connectivity-state.js';
import { ConnectWithResumeResult } from './i-transport-session.js';
import { KeepAliveMonitor } from './internal/keep-alive-monitor.js';
import { ReconnectSupervisor } from './internal/reconnect-supervisor.js';
import { CLOSE_HANDSHAKE_TIMEOUT_MS, WebSocketCloseInfo, closeToStatus } from './internal/ws/websocket-close.js';
import { WebSocketConnection } from './internal/ws/websocket-connection.js';
import { SessionState } from './session-state.js';
import { TransportSession } from './transport-session.js';

export type WebSocketSessionOptions = ChannelConfigOptions;

/**
 * Client session over a WebSocket. It drives the connection state machine; the socket itself is a
 * WebSocketConnection, probing is KeepAliveMonitor's job and retry timing is ReconnectSupervisor's.
 * Counterpart of Nalix.SDK.Transport.WebSocketSession.
 */
export class WebSocketSession extends TransportSession {
  /**
   * Runs after an automatic reconnect resumed the session, before it counts as ready.
   * A failure counts as a failed reconnect attempt.
   */
  public onResumed: (() => Promise<void> | void) | null = null;
  /**
   * Runs after an automatic reconnect had to do a full handshake, before the session counts as ready: the server
   * knows nothing about the previous session, so log in again here. A failure counts as a failed attempt.
   */
  public onReauthenticate: (() => Promise<void> | void) | null = null;

  private _connection: WebSocketConnection | null = null;
  private _connecting: Promise<void> | null = null;
  private _lastClose: WebSocketCloseInfo | null = null;
  private _shutdown: boolean = false;
  // Bumped by every disconnect(): a reconnect that started before it must not publish itself afterwards.
  private _disconnectEpoch: number = 0;
  private _reconnecting: boolean = false;
  private readonly _reconnectSupervisor: ReconnectSupervisor;
  private readonly _keepAlive: KeepAliveMonitor;

  constructor(options: ChannelConfig | WebSocketSessionOptions | string, sessionState?: SessionState) {
    super(options instanceof ChannelConfig ? options : new ChannelConfig(options), sessionState);

    this._reconnectSupervisor = new ReconnectSupervisor(
      () => this.reconnectOnce(),
      this.config.maxReconnectAttempts,
      this.config.reconnectIntervalMs,
      { maxDelayMs: this.config.maxReconnectDelayMs }
    );

    const session = this;
    this._keepAlive = new KeepAliveMonitor(
      {
        get isConnected() {
          return session.isConnected;
        },
        get isNegotiating() {
          return session.isNegotiating;
        },
        ping: (timeoutMs) => this.ping(timeoutMs),
        onKeepAliveFailed: (misses) => this.handleKeepAliveFailure(misses),
      },
      {
        intervalMs: this.config.heartbeatIntervalMs,
        timeoutMs: this.config.heartbeatTimeoutMs,
        missThreshold: this.config.heartbeatMissThreshold,
      }
    );
  }

  /**
   * Creates a session, connects it and, unless `autoHandshake` is false, authenticates it.
   *
   * @example
   * const client = await WebSocketSession.connect('wss://atmosos.eyc.asia/ws/');
   */
  public static async connect(
    options: ChannelConfig | WebSocketSessionOptions | string,
    connectOptions?: { autoHandshake?: boolean }
  ): Promise<WebSocketSession> {
    const session = new WebSocketSession(options);
    await session.connect();
    if (connectOptions?.autoHandshake !== false) {
      await session.connectWithResume();
    }
    return session;
  }

  public get isConnected(): boolean {
    return this._state === ConnectivityState.READY && this._connection?.isOpen === true;
  }

  /** How the most recent WebSocket connection ended, or null while none has closed yet. */
  public get lastClose(): WebSocketCloseInfo | null {
    return this._lastClose;
  }

  /** Opens the WebSocket. Concurrent calls share one attempt. */
  public connect(): Promise<void> {
    if (this.isConnected) {
      return Promise.resolve();
    }
    this._connecting ??= this.openConnection().finally(() => {
      this._connecting = null;
    });
    return this._connecting;
  }

  /**
   * Waits until the session can be used: at once when it is connected, otherwise until the running auto-reconnect
   * has recovered it, authentication included. Rejects when nothing is recovering it, reconnecting gave up or was
   * stopped, or `timeoutMs` passed.
   */
  public override async waitUntilReady(timeoutMs?: number): Promise<void> {
    if (this._reconnectSupervisor.isRecovering) {
      await this._reconnectSupervisor.whenRecovered(timeoutMs);
    }
    await super.waitUntilReady();
  }

  /**
   * Gracefully disconnects: stops auto-reconnect, rejects pending requests with CANCELLED, sends a 1000 close frame
   * and waits for the peer's close frame (at most CLOSE_HANDSHAKE_TIMEOUT_MS), so frames written just before, such
   * as the DISCONNECT of disconnectGracefully(), reach the host. The state is SHUTDOWN as soon as this is called.
   */
  public async disconnect(): Promise<void> {
    const wasOpen = this._state === ConnectivityState.READY;
    this._shutdown = true;
    this._disconnectEpoch++;
    this._reconnectSupervisor.cancel();

    const closing = this.detachConnection()?.close(1000, 'Client disconnected', CLOSE_HANDSHAKE_TIMEOUT_MS);
    const status = new NalixStatus(StatusCode.CANCELLED, 'Session disconnected intentionally');
    this.failInFlight(status);
    this.setState(ConnectivityState.SHUTDOWN);
    if (wasOpen) {
      this._subscriptions.dispatchDisconnected(status);
    }

    const info = await closing;
    if (info) {
      this._lastClose = info;
    }
  }

  public close(): void {
    this.disconnect().catch(() => {});
  }

  /**
   * Swaps the socket for a fresh one before the handshake fallback of connectWithResume(), without the side effects
   * of an intentional disconnect: auto-reconnect stays armed.
   */
  public override async reconnectForResumeFallback(): Promise<void> {
    this.detachConnection()?.abandon(1000, 'Resume rejected; reconnecting for handshake');
    await this.connect();
  }

  protected sendRawFrame(bytes: Uint8Array): void {
    if (!this.isConnected || !this._connection) {
      throw new NalixStatus(StatusCode.UNAVAILABLE, 'WebSocket session is not connected');
    }
    this._connection.send(bytes);
  }

  /** During an automatic reconnect, ready is announced once by reconnectOnce(), after the recovery callbacks. */
  protected override notifyReady(): void {
    if (!this._reconnecting) {
      super.notifyReady();
    }
  }

  // ---- Connection state machine ------------------------------------------------------------------------------------

  private async openConnection(): Promise<void> {
    this._shutdown = false;
    if (!this._reconnecting) {
      this._reconnectSupervisor.rearm();
    }
    this.setState(ConnectivityState.CONNECTING);

    const connection: WebSocketConnection = new WebSocketConnection(this.config.url, this.config.subprotocol, {
      onMessage: (bytes) => {
        if (this._connection === connection) {
          this.handleInboundFrame(bytes);
        }
      },
      onClosed: (info) => this.handleClosed(connection, info),
    });
    this._connection = connection;

    try {
      await connection.open(this.config.connectTimeoutMs);
      if (this._connection !== connection) {
        throw new NalixStatus(StatusCode.CANCELLED, 'Session was disconnected while connecting');
      }
    } catch (err) {
      if (this._connection === connection) {
        this.loseConnection(err as NalixStatus);
      }
      throw err;
    }

    // An automatic reconnect counts as recovered only once the session is authenticated again.
    if (!this._reconnecting) {
      this._reconnectSupervisor.reset();
    }
    this.setState(ConnectivityState.READY);
    this._keepAlive.start();
  }

  private handleClosed(connection: WebSocketConnection, info: WebSocketCloseInfo): void {
    if (this._connection === connection) {
      this._lastClose = info;
      this.loseConnection(closeToStatus(info));
    }
  }

  private handleKeepAliveFailure(misses: number): void {
    this.loseConnection(
      new NalixStatus(StatusCode.UNAVAILABLE, `Keep-alive failed after ${misses} missed PONG(s)`, {
        reason: ProtocolReason.KEEPALIVE_FAILED,
        transient: true,
      })
    );
  }

  /** The connection is gone and nobody asked for it: fail what was in flight and let auto-reconnect take over. */
  private loseConnection(status: NalixStatus): void {
    const wasOpen = this._state === ConnectivityState.READY;
    this.detachConnection()?.abandon();
    this.failInFlight(status);
    this.setState(ConnectivityState.TRANSIENT_FAILURE);
    if (wasOpen) {
      this._subscriptions.dispatchDisconnected(status);
    }
    this.scheduleReconnect();
  }

  private detachConnection(): WebSocketConnection | null {
    this._keepAlive.stop();
    const connection = this._connection;
    this._connection = null;
    return connection;
  }

  // ---- Auto-reconnect ----------------------------------------------------------------------------------------------

  private scheduleReconnect(): void {
    // While an attempt is running, a drop makes that attempt fail; reconnectOnce() then schedules the next one.
    if (this.config.autoReconnect && !this._shutdown && !this._reconnecting) {
      this._reconnectSupervisor.schedule();
    }
  }

  /**
   * One automatic attempt: reopens the transport and, when the session was authenticated, authenticates it again
   * before the backoff is reset. Without that, the reopened connection would carry frames encrypted with a key the
   * new server connection does not know, and the host closes connections that do not authenticate within its
   * handshake timeout (ppn-systems/nalix#486).
   */
  private async reconnectOnce(): Promise<void> {
    const epoch = this._disconnectEpoch;
    const wasStopped = () => epoch !== this._disconnectEpoch;

    this._reconnecting = true;
    let failure: unknown = null;
    try {
      await this.connect();
      if (!wasStopped()) {
        await this.reauthenticate();
      }
    } catch (err) {
      failure = err;
    } finally {
      this._reconnecting = false;
    }

    if (wasStopped()) {
      return;
    }
    if (failure === null && this.isConnected) {
      this._reconnectSupervisor.reset();
      this.notifyReady();
      return;
    }
    // Also covers a connection that came up but could not be authenticated, or dropped again meanwhile.
    this.loseConnection(
      failure instanceof NalixStatus ? failure : new NalixStatus(StatusCode.UNAVAILABLE, 'Reconnect attempt failed')
    );
  }

  private async reauthenticate(): Promise<void> {
    if (!this.config.resumeOnReconnect || !(this.isEncrypted || this.hasResumeState)) {
      return;
    }
    const result: ConnectWithResumeResult = await this.connectWithResume();
    await (result.resumed ? this.onResumed : this.onReauthenticate)?.();
  }
}
