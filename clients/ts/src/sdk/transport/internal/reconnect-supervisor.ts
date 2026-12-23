import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';

export interface ReconnectBackoffOptions {
  /** Longest wait between two attempts, before jitter. Default 30000. */
  maxDelayMs?: number;
  /** Relative spread applied to each wait, so clients do not return in lockstep. Default 0.2 (+/-20%). */
  jitter?: number;
  /** Random source in [0, 1). */
  random?: () => number;
}

interface Waiter {
  resolve(): void;
  reject(status: NalixStatus): void;
}

/**
 * Schedules reconnect attempts with exponential backoff and tells waiters how recovery ended.
 * Counterpart of Nalix.SDK.Transport.Internal.ReconnectSupervisor; the attempt itself is the injected action.
 */
export class ReconnectSupervisor {
  private _attempts: number = 0;
  private _timer: any = null;
  private _cancelled: boolean = false;
  private _recovering: boolean = false;
  private readonly _waiters: Set<Waiter> = new Set();
  private readonly _maxDelayMs: number;
  private readonly _jitter: number;
  private readonly _random: () => number;

  constructor(
    private readonly _reconnectAction: () => Promise<void>,
    private readonly _maxAttempts: number,
    private readonly _intervalMs: number,
    options: ReconnectBackoffOptions = {}
  ) {
    this._maxDelayMs = options.maxDelayMs ?? 30000;
    this._jitter = options.jitter ?? 0.2;
    this._random = options.random ?? Math.random;
  }

  public get attempts(): number {
    return this._attempts;
  }

  public get isScheduled(): boolean {
    return this._timer !== null;
  }

  /** True from the first scheduled attempt until recovery, cancellation or giving up. */
  public get isRecovering(): boolean {
    return this._recovering;
  }

  /**
   * Marks the connection as recovered: resets the attempt counter, drops any pending attempt and releases waiters.
   */
  public reset(): void {
    this.clearTimer();
    this._attempts = 0;
    this._cancelled = false;
    this.settle(null);
  }

  /** Allows scheduling again after cancel(), without touching an ongoing recovery. */
  public rearm(): void {
    if (this._cancelled) {
      this._cancelled = false;
      this._attempts = 0;
    }
  }

  /** Stops reconnecting. Waiters are rejected with CANCELLED. */
  public cancel(): void {
    this.clearTimer();
    this._cancelled = true;
    this.settle(new NalixStatus(StatusCode.CANCELLED, 'Auto-reconnect stopped: the session was disconnected'));
  }

  /**
   * Schedules the next attempt. Returns false when one is already scheduled, reconnecting was cancelled or the
   * attempts are used up.
   */
  public schedule(): boolean {
    if (this._cancelled || this._timer !== null) {
      return false;
    }
    if (this._maxAttempts > 0 && this._attempts >= this._maxAttempts) {
      this.settle(new NalixStatus(StatusCode.UNAVAILABLE, `Auto-reconnect gave up after ${this._attempts} attempt(s)`));
      return false;
    }

    this._attempts++;
    this._recovering = true;
    this._timer = setTimeout(async () => {
      this._timer = null;
      if (!this._cancelled) {
        try {
          await this._reconnectAction();
        } catch {
          // The action schedules the next attempt itself.
        }
      }
    }, this.nextDelayMs());
    return true;
  }

  /** Resolves when the ongoing recovery succeeds; rejects when it is cancelled, gives up or `timeoutMs` passes. */
  public whenRecovered(timeoutMs?: number): Promise<void> {
    return new Promise<void>((resolve, reject) => {
      let timer: ReturnType<typeof setTimeout> | undefined;
      const done = (finish: () => void) => {
        clearTimeout(timer);
        this._waiters.delete(waiter);
        finish();
      };
      const waiter: Waiter = {
        resolve: () => done(resolve),
        reject: (status) => done(() => reject(status)),
      };
      if (timeoutMs !== undefined) {
        timer = setTimeout(
          () => waiter.reject(new NalixStatus(StatusCode.UNAVAILABLE, `Not reconnected within ${timeoutMs}ms`)),
          timeoutMs
        );
      }
      this._waiters.add(waiter);
    });
  }

  private nextDelayMs(): number {
    const base = Math.min(this._maxDelayMs, this._intervalMs * 2 ** Math.min(this._attempts - 1, 30));
    return base * (1 - this._jitter + this._random() * 2 * this._jitter);
  }

  private clearTimer(): void {
    if (this._timer !== null) {
      clearTimeout(this._timer);
      this._timer = null;
    }
  }

  private settle(failure: NalixStatus | null): void {
    this._recovering = false;
    for (const waiter of Array.from(this._waiters)) {
      if (failure) {
        waiter.reject(failure);
      } else {
        waiter.resolve();
      }
    }
  }
}
