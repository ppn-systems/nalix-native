import { NalixStatus, StatusCode } from '../../../../abstractions/nalix-status.js';
import { startTimer } from '../timer.js';
import { WebSocketCloseInfo } from './websocket-close.js';

export interface WebSocketConnectionHandlers {
  onMessage(bytes: Uint8Array): void;
  /** The open connection ended without this side asking for it. */
  onClosed(info: WebSocketCloseInfo): void;
}

type Phase = 'opening' | 'open' | 'closing' | 'closed';

/**
 * Exactly one WebSocket, from opening to closing. A reconnect uses a new instance, so events of an old socket can
 * never reach the session that has moved on.
 */
export class WebSocketConnection {
  private _ws: WebSocket | null = null;
  private _phase: Phase = 'opening';
  private _rejectOpen: ((status: NalixStatus) => void) | null = null;
  private _onCloseEvent: ((info: WebSocketCloseInfo) => void) | null = null;

  constructor(
    private readonly _url: string,
    private readonly _subprotocol: string | undefined,
    private readonly _handlers: WebSocketConnectionHandlers
  ) {}

  public get isOpen(): boolean {
    return this._phase === 'open' && this._ws?.readyState === globalThis.WebSocket.OPEN;
  }

  /** Opens the socket. A `timeoutMs` of 0 sets no limit. */
  public open(timeoutMs: number): Promise<void> {
    const WebSocketImpl = globalThis.WebSocket;
    if (!WebSocketImpl) {
      this._phase = 'closed';
      return Promise.reject(
        new NalixStatus(StatusCode.UNAVAILABLE, 'WebSocket implementation not found in global environment')
      );
    }

    return new Promise<void>((resolve, reject) => {
      const stopTimer = startTimer(timeoutMs || Number.POSITIVE_INFINITY, () =>
        fail(new NalixStatus(StatusCode.DEADLINE_EXCEEDED, `Connection to ${this._url} timed out`))
      );
      const settle = (): boolean => {
        stopTimer();
        const pending = this._rejectOpen !== null;
        this._rejectOpen = null;
        return pending;
      };
      const fail = (status: NalixStatus) => {
        if (settle()) {
          this._phase = 'closed';
          this.closeSocket();
          reject(status);
        }
      };
      this._rejectOpen = fail;

      try {
        const ws = this._subprotocol ? new WebSocketImpl(this._url, this._subprotocol) : new WebSocketImpl(this._url);
        this._ws = ws;
        ws.binaryType = 'arraybuffer';
        ws.onopen = () => {
          if (settle()) {
            this._phase = 'open';
            resolve();
          }
        };
        ws.onerror = () => fail(new NalixStatus(StatusCode.UNAVAILABLE, `Failed to connect to ${this._url}`));
        ws.onmessage = (event: MessageEvent) => this.handleMessage(event.data);
        ws.onclose = (event: CloseEvent) => {
          fail(new NalixStatus(StatusCode.UNAVAILABLE, `Connection to ${this._url} was closed while opening`));
          this.handleClose(event);
        };
      } catch (err: any) {
        fail(new NalixStatus(StatusCode.INTERNAL, err?.message ?? 'Failed to instantiate WebSocket'));
      }
    });
  }

  public send(bytes: Uint8Array): void {
    if (!this.isOpen) {
      throw new NalixStatus(StatusCode.UNAVAILABLE, 'WebSocket session is not connected');
    }
    this._ws!.send(bytes);
  }

  /**
   * Sends a close frame and waits for the peer's, at most `timeoutMs`, so frames written just before still arrive.
   * Resolves with how the connection ended, or null when it was not open.
   */
  public close(code: number, reason: string, timeoutMs: number): Promise<WebSocketCloseInfo | null> {
    if (this._phase !== 'open') {
      this.abandon(code, reason);
      return Promise.resolve(null);
    }
    this._phase = 'closing';
    return new Promise((resolve) => {
      const timer = setTimeout(
        // The peer did not answer in time; the runtime finishes the close later.
        () => finish({ code: 1006, reason: 'Closing handshake timed out', wasClean: false, initiatedByClient: true }),
        timeoutMs
      );
      const finish = (info: WebSocketCloseInfo) => {
        clearTimeout(timer);
        this._onCloseEvent = null;
        this._phase = 'closed';
        resolve(info);
      };
      this._onCloseEvent = finish;
      this.closeSocket(code, reason);
    });
  }

  /** Lets go of the socket at once: no further events are delivered, a pending open() is rejected with CANCELLED. */
  public abandon(code: number = 1000, reason: string = ''): void {
    this._rejectOpen?.(new NalixStatus(StatusCode.CANCELLED, 'Connection attempt was cancelled'));
    if (this._phase !== 'closed') {
      this._phase = 'closed';
      this.closeSocket(code, reason);
    }
  }

  private closeSocket(code?: number, reason?: string): void {
    try {
      this._ws?.close(code, reason);
    } catch {
      // Already closing or closed.
    }
  }

  private handleMessage(data: unknown): void {
    if (this._phase === 'closed') {
      return;
    }
    if (data instanceof ArrayBuffer) {
      this._handlers.onMessage(new Uint8Array(data));
    } else if (ArrayBuffer.isView(data)) {
      this._handlers.onMessage(new Uint8Array(data.buffer, data.byteOffset, data.byteLength));
    }
    // Text frames are not part of the protocol.
  }

  private handleClose(event: CloseEvent): void {
    const info: WebSocketCloseInfo = {
      code: event?.code ?? 1005,
      reason: event?.reason ?? '',
      wasClean: event?.wasClean ?? false,
      initiatedByClient: this._phase === 'closing',
    };
    if (this._phase === 'closing') {
      this._onCloseEvent?.(info);
    } else if (this._phase === 'open') {
      this._phase = 'closed';
      this._handlers.onClosed(info);
    }
  }
}
