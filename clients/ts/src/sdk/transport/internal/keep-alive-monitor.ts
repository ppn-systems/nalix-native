/** The session operations and settings the monitor works with. */
export interface KeepAliveTarget {
  readonly isConnected: boolean;
  /** True while a handshake or resume is running; probes are skipped then. */
  readonly isNegotiating: boolean;
  ping(timeoutMs: number): Promise<unknown>;
  /** Called once when `missThreshold` pings in a row went unanswered. */
  onKeepAliveFailed(misses: number, lastError: unknown): void;
}

export interface KeepAliveOptions {
  /** 0 or less disables the monitor. */
  intervalMs: number;
  timeoutMs: number;
  missThreshold: number;
}

/** Shortest PONG timeout accepted, as in the C# SDK. */
const MIN_TIMEOUT_MS = 100;

/**
 * Pings the server while the connection is idle or busy and reports it dead after several missed PONGs in a row.
 * Counterpart of Nalix.SDK.Transport.Internal.KeepAliveMonitor.
 */
export class KeepAliveMonitor {
  private _timer: ReturnType<typeof setTimeout> | null = null;
  // Bumped by start() and stop(): a ping still in flight then belongs to an old run and is ignored.
  private _run = 0;
  private _misses = 0;

  constructor(
    private readonly _target: KeepAliveTarget,
    private readonly _options: KeepAliveOptions
  ) {}

  public start(): void {
    this.stop();
    if (this._options.intervalMs > 0) {
      this._misses = 0;
      this.scheduleNext(this._run);
    }
  }

  public stop(): void {
    this._run++;
    if (this._timer !== null) {
      clearTimeout(this._timer);
      this._timer = null;
    }
  }

  private scheduleNext(run: number): void {
    this._timer = setTimeout(() => void this.probe(run), this._options.intervalMs);
  }

  private async probe(run: number): Promise<void> {
    if (this._target.isConnected && !this._target.isNegotiating) {
      try {
        await this._target.ping(Math.max(MIN_TIMEOUT_MS, this._options.timeoutMs));
        this._misses = 0;
      } catch (err) {
        if (run !== this._run) {
          return;
        }
        this._misses++;
        if (this._misses >= Math.max(1, this._options.missThreshold)) {
          this.stop();
          this._target.onKeepAliveFailed(this._misses, err);
          return;
        }
      }
    }
    if (run === this._run) {
      this.scheduleNext(run);
    }
  }
}
