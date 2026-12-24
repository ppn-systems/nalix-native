import { NalixStatus, StatusCode } from '../../abstractions/nalix-status.js';
import { ProtocolReason } from '../../abstractions/networking/protocols/index.js';
import { ChannelConfig, ChannelConfigOptions } from '../options/channel-config.js';
import { ConnectivityState } from './connectivity-state.js';
import { ConnectOptions, ConnectWithResumeOptions, ConnectWithResumeResult } from './i-transport-session.js';
import { cancelled, onAbort, throwIfAborted } from './internal/abort.js';
import { KeepAliveMonitor } from './internal/keep-alive-monitor.js';
import { ReconnectSupervisor } from './internal/reconnect-supervisor.js';
import { SharedRun } from './internal/shared-run.js';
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
  private _connecting: SharedRun<void> | null = null;
  // The running connectWithResume(), whoever called it. An automatic attempt keeps it until its callbacks have run.
  private _authenticating: SharedRun<ConnectWithResumeResult> | null = null;
  private _lastClose: WebSocketCloseInfo | null = null;
  private _shutdown: boolean = false;
  // Bumped by every disconnect(): a reconnect that started before it must not publish itself afterwards.
  private _disconnectEpoch: number = 0;
  // The automatic attempt that is running.
  private _attempt: { readonly authenticates: boolean } | null = null;
  // About the open connection. While it awaits its authentication, it carries no packets of the application.
  private _awaitsAuthentication: boolean = false;
  private _isAuthenticated: boolean = false;
  private readonly _reconnectSupervisor: ReconnectSupervisor;
  private readonly _keepAlive: KeepAliveMonitor;

  constructor(options: ChannelConfig | WebSocketSessionOptions | string, sessionState?: SessionState) {
    super(options instanceof ChannelConfig ? options : new ChannelConfig(options), sessionState);

    this._reconnectSupervisor = new ReconnectSupervisor(
      () => this.reconnectOnce(),
      this.config.maxReconnectAttempts,
      this.config.reconnectIntervalMs,
      {
        maxDelayMs: this.config.maxReconnectDelayMs,
        // Told once the lost connection is dealt with: the listener may close the session or connect again.
        onGaveUp: (status) => queueMicrotask(() => this._subscriptions.dispatchError(status)),
      }
    );

    const session = this;
    this._keepAlive = new KeepAliveMonitor(
      {
        get isConnected() {
          return session.isReady;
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
   * Creates a session, connects it and, unless `autoHandshake` is false, authenticates it. If that fails, the session
   * is closed and does not reconnect.
   *
   * @example
   * const client = await WebSocketSession.connect('wss://atmosos.eyc.asia/ws/');
   */
  public static async connect(
    options: ChannelConfig | WebSocketSessionOptions | string,
    connectOptions?: { autoHandshake?: boolean; signal?: AbortSignal }
  ): Promise<WebSocketSession> {
    const session = new WebSocketSession(options);
    try {
      const { autoHandshake, signal } = connectOptions ?? {};
      await session.connect({ signal });
      if (autoHandshake !== false) {
        await session.connectWithResume({ signal });
      }
      return session;
    } catch (err) {
      session.close();
      throw err;
    }
  }

  public get isConnected(): boolean {
    return this._state === ConnectivityState.READY && this._connection?.isOpen === true;
  }

  protected override get isReady(): boolean {
    return this.isConnected && !this._awaitsAuthentication;
  }

  /** How the most recent WebSocket connection ended, or null while none has closed yet. */
  public get lastClose(): WebSocketCloseInfo | null {
    return this._lastClose;
  }

  /**
   * Opens the WebSocket. Concurrent calls share one attempt. An aborted one does not start auto-reconnect, but one that
   * is running already goes on.
   */
  public connect(options?: ConnectOptions): Promise<void> {
    const signal = options?.signal;
    this.dropClosingConnection();
    if (signal?.aborted) {
      return Promise.reject(cancelled());
    }
    if (this._connecting && !this._connecting.signal.aborted) {
      return this._connecting.join(signal);
    }
    if (this.isConnected) {
      return Promise.resolve();
    }

    // Published before openConnection() runs: a state listener may disconnect and connect again meanwhile.
    const run = new SharedRun<void>();
    this._connecting = run;
    const connected = run.join(signal);
    const end = () => {
      if (this._connecting === run) {
        this._connecting = null;
      }
    };
    this.openConnection(run).then(
      () => (end(), run.succeed()),
      (err) => (end(), run.fail(err))
    );
    return connected;
  }

  /**
   * Connects if needed, then resumes the session or falls back to a full handshake when allowed. Does nothing when that
   * is done already: servers end a connection that authenticates twice. Calls made while another one or an automatic
   * reconnect is at it share it, with the options of the first. Until it is done, packets of the application wait.
   */
  public override async connectWithResume(options?: ConnectWithResumeOptions): Promise<ConnectWithResumeResult> {
    this.dropClosingConnection();
    throwIfAborted(options?.signal);
    if (this.isConnected && this._isAuthenticated && !this._authenticating) {
      return { resumed: true, reason: ProtocolReason.NONE };
    }
    return this.authentication(options);
  }

  /**
   * Waits until the session can be used: at once when it is, otherwise until the running connectWithResume() or
   * auto-reconnect is done, authentication included. Rejects when neither is running, when it failed, gave up or was
   * stopped, `timeoutMs` (0: no limit) passed or `signal` is aborted.
   */
  public override async waitUntilReady(timeoutMs?: number, signal?: AbortSignal): Promise<void> {
    throwIfAborted(signal);
    if (this._reconnectSupervisor.isRecovering || (this._authenticating && !this.isReady)) {
      await this._reconnectSupervisor.whenRecovered(timeoutMs, signal);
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
    const authenticating = this._authenticating;
    this._shutdown = true;
    this._disconnectEpoch++;
    this._connecting = null;
    this._authenticating = null;
    this._attempt = null;
    this._reconnectSupervisor.cancel();

    const closing = this.detachConnection()?.close(1000, 'Client disconnected', CLOSE_HANDSHAKE_TIMEOUT_MS);
    const status = new NalixStatus(StatusCode.CANCELLED, 'Session disconnected intentionally');
    this.failInFlight(status);
    authenticating?.stop(status); // it may be between two steps, about to connect again
    this.cancelRetries(status);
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
   * of an intentional disconnect: auto-reconnect stays armed. When the connection was lost during the resume and
   * somebody, such as a state listener, is connecting again already, that connection is used.
   */
  public override async reconnectForResumeFallback(options?: ConnectOptions): Promise<void> {
    throwIfAborted(options?.signal);
    if (!this._connecting) {
      this.detachConnection()?.abandon(1000, 'Resume rejected; reconnecting for handshake');
      const why = 'The connection was replaced after a rejected resume';
      this.failRequests(new NalixStatus(StatusCode.UNAVAILABLE, why, { transient: true }));
    }
    await this.connect(options);
  }

  protected sendRawFrame(bytes: Uint8Array): void {
    if (!this.isConnected || !this._connection) {
      throw new NalixStatus(StatusCode.UNAVAILABLE, 'WebSocket session is not connected');
    }
    this._connection.send(bytes);
  }

  /** The session is authenticated. An automatic reconnect tells so once, after the recovery callbacks. */
  protected override notifyReady(): void {
    if (!this.isConnected) {
      return; // given up or disconnected at the last moment
    }
    this._awaitsAuthentication = false;
    this._isAuthenticated = true;
    this._authenticating?.complete();
    if (!this._attempt) {
      this.announceRecovery();
    }
  }

  private announceRecovery(): void {
    this._reconnectSupervisor.reset();
    super.notifyReady();
  }

  // ---- Connection state machine ------------------------------------------------------------------------------------

  private async openConnection(run: SharedRun<void>): Promise<void> {
    const epoch = this._disconnectEpoch;
    const { signal } = run;
    this._shutdown = false;
    if (!this._attempt) {
      this._reconnectSupervisor.rearm();
      this._reconnectSupervisor.dropAttempt();
    }
    this._isAuthenticated = false;
    this._awaitsAuthentication =
      this._authenticating !== null || (this._reconnectSupervisor.isRecovering && this.reauthenticates);
    this.setState(ConnectivityState.CONNECTING);
    if (epoch !== this._disconnectEpoch) {
      throw new NalixStatus(StatusCode.CANCELLED, 'Session was disconnected while connecting');
    }
    if (signal.aborted) {
      // A listener gave up. It may have connected again already.
      if (!this._connection) {
        this.loseConnection(cancelled(), true);
      }
      throw cancelled();
    }

    const connection: WebSocketConnection = new WebSocketConnection(this.config.url, this.config.subprotocol, {
      onMessage: (bytes) => {
        if (this._connection === connection) {
          this.handleInboundFrame(bytes);
        }
      },
      onClosed: (info) => this.handleClosed(connection, info),
    });
    this._connection = connection;
    onAbort(signal, (status) => {
      if (this._connection === connection) {
        this.loseConnection(status, true);
      }
    });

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

    // A lost connection counts as recovered only once the session is authenticated again.
    if (!this._attempt && !this._awaitsAuthentication) {
      this._reconnectSupervisor.reset();
    }
    this._keepAlive.start();
    run.complete();
    this.setState(ConnectivityState.READY);
    if (this._connection !== connection) {
      throw new NalixStatus(StatusCode.CANCELLED, 'Session was disconnected while connecting');
    }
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

  /**
   * The connection is gone: fail what was in flight and let auto-reconnect take over. When the caller `gaveUp` on it,
   * only a recovery that was running before goes on.
   */
  private loseConnection(status: NalixStatus, gaveUp: boolean = false): void {
    const wasOpen = this._state === ConnectivityState.READY;
    this.detachConnection()?.abandon();
    this.failInFlight(status);
    if (!gaveUp || this._reconnectSupervisor.isRecovering) {
      this.scheduleReconnect(); // before any listener runs: one that connects takes the recovery over
    }
    this.setState(ConnectivityState.TRANSIENT_FAILURE);
    if (wasOpen) {
      this._subscriptions.dispatchDisconnected(status);
    }
  }

  /** The server has said that it closes the connection, which is not over yet: whoever connects needs another one. */
  private dropClosingConnection(): void {
    if (this._connection && !this._connecting && !this.isConnected) {
      this.loseConnection(
        new NalixStatus(StatusCode.UNAVAILABLE, 'The server is closing the connection', { transient: true })
      );
    }
  }

  private detachConnection(): WebSocketConnection | null {
    this._keepAlive.stop();
    this.forgetAuthentication();
    const connection = this._connection;
    this._connection = null;
    return connection;
  }

  // ---- Authentication ----------------------------------------------------------------------------------------------

  /** Whether auto-reconnect has to authenticate the connection it opens. */
  private get reauthenticates(): boolean {
    return this.config.resumeOnReconnect && this.isSecureSession;
  }

  /** Joins the running connectWithResume() or begins one. */
  private authentication(options?: ConnectWithResumeOptions): Promise<ConnectWithResumeResult> {
    const signal = options?.signal;
    const running = this._authenticating;
    if (running) {
      const result = running.join(signal);
      if (!this.isConnected) {
        // Its connection is being lost. It goes on with the next one, and tells why that fails if it does.
        this.connect({ signal }).catch(() => {});
      }
      return result;
    }

    const run = new SharedRun<ConnectWithResumeResult>();
    this._authenticating = run;
    this._awaitsAuthentication = true;
    this.requireAuthentication();
    const result = run.join(signal);
    if (this._attempt?.authenticates) {
      run.join().catch(() => {}); // for the automatic attempt, which waits for it once it is connected
    }
    void this.authenticate(run, options);
    return result;
  }

  private async authenticate(
    run: SharedRun<ConnectWithResumeResult>,
    options: ConnectWithResumeOptions | undefined
  ): Promise<void> {
    const { signal } = run;
    onAbort(signal, (status) => {
      if (this._authenticating !== run) {
        return; // disconnect() has dealt with everything
      }
      this._authenticating = null;
      if (this._connection && !this._connecting) {
        // At once: the server is in the middle of the exchange, and the next call must not use this connection.
        this.loseConnection(status, true);
      }
    });

    let result: ConnectWithResumeResult | null;
    let failure: unknown;
    do {
      result = null;
      try {
        if (this._connecting) {
          await this.connect({ signal });
        }
        result = await super.connectWithResume({ ...options, signal });
      } catch (err) {
        failure = err;
      }
      // Lost, and somebody such as a state listener connects again already: go on with that connection.
    } while (this._connecting && this._authenticating === run);

    // The rest in one step, so that whoever calls next begins anew.
    const isCurrent = this._authenticating === run; // not when it was given up, nor after disconnect()
    if (result) {
      if (isCurrent && !this._attempt) {
        this._authenticating = null; // an automatic attempt keeps it until it ends
      }
      run.succeed(result);
      return;
    }
    if (isCurrent) {
      this._authenticating = null;
      if (this._attempt?.authenticates) {
        this.failAttempt(failure);
      }
    }
    if (!this._authenticating && !this._reconnectSupervisor.isRecovering) {
      this._reconnectSupervisor.release();
    }
    run.fail(failure);
  }

  /** Forgets an authentication that is over. One that is running may go on with another connection. */
  private forgetAuthentication(): void {
    if (this._authenticating?.isOver) {
      this._authenticating = null;
    }
  }

  // ---- Auto-reconnect ----------------------------------------------------------------------------------------------

  private scheduleReconnect(): void {
    // While an attempt is running, a drop makes that attempt fail; reconnectOnce() then schedules the next one.
    if (this.config.autoReconnect && !this._shutdown && !this._attempt) {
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
    const authenticates = this.reauthenticates;

    this._attempt = { authenticates };
    let connection: WebSocketConnection | null;
    let failure: unknown;
    do {
      connection = null;
      failure = null;
      try {
        await this.connect();
        const result = authenticates && !wasStopped() ? await this.authentication() : null;
        connection = this._connection;
        if (result && connection && !wasStopped()) {
          await (result.resumed ? this.onResumed : this.onReauthenticate)?.();
        }
      } catch (err) {
        failure = err;
      }
      if (wasStopped()) {
        return;
      }
      // Lost, and somebody such as a state listener has connected again meanwhile: go on with that connection.
    } while (this._connection && this._connection !== connection);

    this._attempt = null;
    this.forgetAuthentication();
    if (failure === null && this.isReady) {
      this.announceRecovery();
    } else if (failure !== null || authenticates || !this.isConnected) {
      this.failAttempt(failure); // also when the connection was lost during a callback that did not mind
    }
    // Otherwise the application is authenticating the connection itself, which will announce it.
  }

  private failAttempt(failure: unknown): void {
    this.loseConnection(
      failure instanceof NalixStatus ? failure : new NalixStatus(StatusCode.UNAVAILABLE, 'Reconnect attempt failed')
    );
  }
}
