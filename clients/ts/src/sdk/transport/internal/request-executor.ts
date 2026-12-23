import { Packet, PacketHeader } from '../../../abstractions/networking/packets/index.js';
import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';
import { RequestBudget, RequestOptions } from '../../options/request-options.js';
import { abortable, throwIfAborted } from './abort.js';
import { PendingRequestManager } from './pending-request-table.js';

/** What the executor needs from the session that sends the frames. */
export interface RequestTransport {
  readonly isConnected: boolean;
  readonly defaultTimeoutMs: number;
  waitUntilReady(timeoutMs: number): Promise<void>;
  nextSequenceId(): number;
  encodeFrame(packet: Packet, encrypt?: boolean): Uint8Array;
  writeFrame(bytes: Uint8Array): void;
}

/**
 * Runs the register -> send -> await cycle of a correlated request, with retries inside one time budget.
 * Counterpart of Nalix.SDK.Transport.Extensions.RequestExtensions.
 */
export class RequestExecutor {
  constructor(
    private readonly _transport: RequestTransport,
    private readonly _pending: PendingRequestManager
  ) {}

  public async execute(packet: Packet, options: RequestOptions): Promise<Packet> {
    const budget = new RequestBudget(options, this._transport.defaultTimeoutMs);

    const { signal } = options;
    throwIfAborted(signal);
    if (!this._transport.isConnected) {
      await abortable(this._transport.waitUntilReady(budget.attemptTimeoutMs() ?? 0), signal);
    }

    // One sequence ID for all attempts, so a late reply to an earlier attempt still completes the request.
    // The caller's packet is not stamped: sending the same object again must get a new sequence ID.
    const h = packet.header;
    const request = new Packet(
      new PacketHeader(h.opcode, h.flags, h.priority, h.sequenceId || this._transport.nextSequenceId()),
      packet.payload
    );

    let failure = new NalixStatus(StatusCode.DEADLINE_EXCEEDED, `Request opcode 0x${h.opcode.toString(16)} ran out of time`);
    for (let attempt = 1; ; attempt++) {
      const timeoutMs = budget.attemptTimeoutMs();
      if (timeoutMs === null) {
        throw failure;
      }
      try {
        return await this.attempt(request, timeoutMs, options);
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
      await abortable(new Promise<void>((resolve) => setTimeout(resolve, delay)), signal);
    }
  }

  /** Everything up to the returned promise runs synchronously, so frames leave in the order requests are made. */
  private attempt(request: Packet, timeoutMs: number, options: RequestOptions): Promise<Packet> {
    const { sequenceId, opcode } = request.header;
    const bytes = this._transport.encodeFrame(request, options.encrypt);
    const reply = this._pending.register(sequenceId, opcode, timeoutMs, options.predicate, options.signal);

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
