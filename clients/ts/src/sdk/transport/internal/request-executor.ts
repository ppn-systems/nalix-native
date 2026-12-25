import { Packet, PacketHeader } from '../../../abstractions/networking/packets/index.js';
import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';
import { RequestBudget, RequestOptions } from '../../options/request-options.js';
import { abortable, onAbort, throwIfAborted } from './abort.js';
import { PendingRequestManager } from './pending-request-table.js';
import { startTimer } from './timer.js';

/** What the executor needs from the session that sends the frames. */
export interface RequestTransport {
  /** Whether application packets can be sent now. */
  readonly isReady: boolean;
  readonly defaultTimeoutMs: number;
  waitUntilReady(timeoutMs: number, signal?: AbortSignal): Promise<void>;
  nextSequenceId(): number;
  encodeFrame(packet: Packet, encrypt?: boolean): Uint8Array;
  writeFrame(bytes: Uint8Array): void;
}

/** What the session knows about a request that its caller did not say. */
export interface RequestKind {
  /** Part of a handshake or resume: it does not wait until the session is ready. */
  readonly negotiating?: boolean;
  /** Only a packet with this opcode is a reply. */
  readonly replyOpcode?: number;
}

/**
 * Runs the register -> send -> await cycle of a correlated request, with retries inside one time budget.
 * Counterpart of Nalix.SDK.Transport.Extensions.RequestExtensions.
 */
export class RequestExecutor {
  private readonly _pauses: Set<(status: NalixStatus) => void> = new Set();

  constructor(
    private readonly _transport: RequestTransport,
    private readonly _pending: PendingRequestManager
  ) {}

  /** Fails the requests that are waiting to retry. */
  public cancelRetries(status: NalixStatus): void {
    for (const giveUp of Array.from(this._pauses)) {
      giveUp(status);
    }
  }

  /** Runs a request. */
  public async execute(packet: Packet, options: RequestOptions, how: RequestKind = {}): Promise<Packet> {
    const budget = new RequestBudget(options, this._transport.defaultTimeoutMs);

    const { signal } = options;
    throwIfAborted(signal);

    // One sequence ID for all attempts, so a late reply to an earlier attempt still completes the request.
    // The caller's packet is not stamped: sending the same object again must get a new sequence ID.
    const h = packet.header;
    const request = new Packet(
      new PacketHeader(h.opcode, h.flags, h.priority, h.sequenceId || this._transport.nextSequenceId()),
      packet.payload
    );

    let failure = new NalixStatus(StatusCode.DEADLINE_EXCEEDED, `Request opcode 0x${h.opcode.toString(16)} ran out of time`);
    for (let attempt = 1; ; attempt++) {
      let timeoutMs = budget.attemptTimeoutMs();
      if (timeoutMs !== null && !how.negotiating && !this._transport.isReady) {
        await abortable(this._transport.waitUntilReady(timeoutMs, signal), signal); // an override may ignore the signal
        timeoutMs = budget.attemptTimeoutMs();
      }
      if (timeoutMs === null) {
        throw failure;
      }
      throwIfAborted(signal); // while it waited
      try {
        return await this.attempt(request, timeoutMs, options, how.replyOpcode);
      } catch (err) {
        if (attempt >= budget.totalAttempts || !budget.canRetry(err)) {
          throw err;
        }
        failure = err;
      }
      const delay = budget.retryDelayMs(attempt, failure);
      if (delay === null) {
        throw failure; // the wait would overrun the deadline: report what the last attempt said
      }
      await this.pause(delay, signal);
    }
  }

  /** The wait before a retry. A lost connection does not end it, disconnect() does. */
  private pause(delayMs: number, signal: AbortSignal | undefined): Promise<void> {
    return new Promise<void>((resolve, reject) => {
      let stopListening: () => void = () => {};
      const settle = () => {
        stopTimer();
        stopListening();
        this._pauses.delete(giveUp);
      };
      const giveUp = (status: NalixStatus) => (settle(), reject(status));
      const stopTimer = startTimer(delayMs, () => (settle(), resolve()));
      this._pauses.add(giveUp);
      stopListening = onAbort(signal, giveUp);
    });
  }

  /** Everything up to the returned promise runs synchronously, so frames leave in the order requests are made. */
  private attempt(
    request: Packet,
    timeoutMs: number,
    options: RequestOptions,
    replyOpcode: number | undefined
  ): Promise<Packet> {
    const { sequenceId, opcode } = request.header;
    const bytes = this._transport.encodeFrame(request, options.encrypt);
    const reply = this._pending.register(sequenceId, opcode, timeoutMs, options.predicate, options.signal, replyOpcode);

    try {
      this._transport.writeFrame(bytes);
    } catch (err: any) {
      const status =
        err instanceof NalixStatus
          ? err
          : new NalixStatus(StatusCode.INTERNAL, err?.message ?? 'Failed to send request frame');
      reply.catch(() => {}); // the caller gets `status` below
      this._pending.cancel(sequenceId, status);
      throw status;
    }

    options.onSent?.();
    return reply;
  }
}
