import { Packet } from '../../abstractions/networking/packets/index.js';
import { ProtocolAdvice } from '../../abstractions/networking/protocols/index.js';
import { NalixStatus, StatusCode } from '../../abstractions/nalix-status.js';

/** Longest server-suggested wait a retry honours by default. */
export const DEFAULT_MAX_RETRY_AFTER_MS = 30_000;

/**
 * Options of a correlated request. Matches Nalix.SDK.Options.RequestOptions.
 */
export interface RequestOptions {
  /** How long one attempt waits for its reply. Default ChannelConfig.requestTimeoutMs; 0 sets no limit. */
  timeoutMs?: number;
  flags?: number;
  priority?: number;
  /** Explicit sequence ID. Left out or 0, the session assigns one. */
  sequenceId?: number;
  /**
   * Replaces the default match by sequence ID. Without a packet class it sees every inbound packet, whatever its
   * opcode. If it throws, the request fails.
   */
  predicate?: (packet: Packet) => boolean;
  /** Overrides whether the frame is encrypted. */
  encrypt?: boolean;
  /**
   * Extra attempts after one that timed out (default 0). Use it for idempotent requests only: the server may have
   * processed an attempt whose reply was lost.
   */
  retryCount?: number;
  /** Wait before the first retry; doubles for each further one, with +/-20% jitter. Default 0. */
  retryDelayMs?: number;
  /** Budget for all attempts and waits together. 0 (default) means no overall limit. */
  deadlineMs?: number;
  /** Also retry a request the server rejected with advice RETRY (for example RATE_LIMITED). Default false. */
  retryOnRejection?: boolean;
  /** Cap on the wait a rejection asks for. Default 30000. */
  maxRetryAfterMs?: number;
  /** Gives up with CANCELLED. The server may still process the request. */
  signal?: AbortSignal;
  /** Runs synchronously right after the frame was handed to the transport, before any later frame is encoded. */
  onSent?: () => void;
}

/**
 * Time and attempt budget of one request: how long an attempt may take, whether a failure may be retried and how
 * long to wait first.
 */
export class RequestBudget {
  private readonly _startedAt = performance.now();
  public readonly totalAttempts: number;

  constructor(
    private readonly _options: RequestOptions,
    private readonly _defaultTimeoutMs: number,
    private readonly _random: () => number = Math.random
  ) {
    for (const name of ['timeoutMs', 'retryCount', 'retryDelayMs', 'deadlineMs', 'maxRetryAfterMs'] as const) {
      const value = _options[name];
      if (value !== undefined && !(value >= 0)) {
        throw new NalixStatus(StatusCode.INVALID_ARGUMENT, `${name} must be >= 0, got ${value}`);
      }
    }
    this.totalAttempts = Math.floor(_options.retryCount ?? 0) + 1;
  }

  /** Timeout of the attempt that starts now, Infinity for none, or null when the overall deadline has passed. */
  public attemptTimeoutMs(): number | null {
    const timeout = (this._options.timeoutMs ?? this._defaultTimeoutMs) || Number.POSITIVE_INFINITY;
    const left = this.remainingMs();
    return left <= 0 ? null : Math.min(timeout, left);
  }

  public canRetry(error: unknown): error is NalixStatus {
    if (!(error instanceof NalixStatus)) {
      return false;
    }
    if (error.details?.advice !== undefined) {
      return this._options.retryOnRejection === true && error.details.advice === ProtocolAdvice.RETRY;
    }
    return error.code === StatusCode.DEADLINE_EXCEEDED;
  }

  /** Wait before retry number `retry` (1-based) after `error`, or null when it would not fit in the deadline. */
  public retryDelayMs(retry: number, error: NalixStatus): number | null {
    const serverWait = Math.min(
      error.details?.retryAfterMs ?? 0,
      this._options.maxRetryAfterMs ?? DEFAULT_MAX_RETRY_AFTER_MS
    );
    const backoff = (this._options.retryDelayMs ?? 0) * 2 ** (retry - 1) * (0.8 + this._random() * 0.4);
    const delay = Math.max(backoff, serverWait);
    return delay >= this.remainingMs() ? null : delay;
  }

  private remainingMs(): number {
    const deadline = this._options.deadlineMs ?? 0;
    return deadline > 0 ? deadline - (performance.now() - this._startedAt) : Number.POSITIVE_INFINITY;
  }
}
