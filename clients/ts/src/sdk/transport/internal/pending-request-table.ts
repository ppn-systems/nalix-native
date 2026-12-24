import { Packet } from '../../../abstractions/networking/packets/index.js';
import { ProtocolOpCode } from '../../../abstractions/networking/protocols/index.js';
import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';
import { onAbort } from './abort.js';
import { startTimer } from './timer.js';

export interface PendingWaiter {
  readonly sequenceId: number;
  readonly opcode: number;
  readonly matches: (packet: Packet) => boolean;
  readonly resolve: (packet: Packet) => void;
  readonly reject: (err: NalixStatus) => void;
}

/**
 * Manages in-flight correlated request-response transactions.
 * Counterpart of Nalix.SDK.Transport.Internal.PendingRequestTable: registering awaiters, matching incoming responses,
 * enforcing request deadlines/timeouts, and draining pending requests upon connection teardown.
 */
export class PendingRequestManager {
  private readonly _waiters: Set<PendingWaiter> = new Set();

  /**
   * Gets the number of currently active pending requests.
   */
  public get count(): number {
    return this._waiters.size;
  }

  /**
   * Registers a new pending request waiter with an automatic timeout deadline. A `timeoutMs` of 0 sets none.
   */
  public register(
    sequenceId: number,
    opcode: number,
    timeoutMs: number,
    predicate?: (packet: Packet) => boolean,
    signal?: AbortSignal
  ): Promise<Packet> {
    return new Promise<Packet>((resolve, reject) => {
      let stopListening: () => void = () => {};
      const settle = () => {
        stopTimer();
        stopListening();
        this._waiters.delete(waiter);
      };
      const stopTimer = startTimer(timeoutMs || Number.POSITIVE_INFINITY, () =>
        waiter.reject(
          new NalixStatus(
            StatusCode.DEADLINE_EXCEEDED,
            `Request opcode 0x${opcode.toString(16)} (seq ${sequenceId}) timed out after ${timeoutMs}ms`
          )
        )
      );

      const waiter: PendingWaiter = {
        sequenceId,
        opcode,
        matches: (incoming: Packet) => {
          if (predicate) {
            return predicate(incoming);
          }
          // A SYSTEM_DIRECTIVE echoing the sequence ID is a verdict on the request, not its reply;
          // FAIL directives are handled before this matcher runs.
          if (incoming.header.opcode === ProtocolOpCode.SYSTEM_DIRECTIVE && opcode !== ProtocolOpCode.SYSTEM_DIRECTIVE) {
            return false;
          }
          return incoming.header.sequenceId === sequenceId;
        },
        resolve: (pkt: Packet) => {
          settle();
          resolve(pkt);
        },
        reject: (err: NalixStatus) => {
          settle();
          reject(err);
        },
      };

      this._waiters.add(waiter);
      stopListening = onAbort(signal, waiter.reject);
    });
  }

  /**
   * Attempts to match and resolve an incoming packet against active pending requests.
   * Returns true if a matching waiter was found and resolved; false otherwise.
   * A predicate that throws fails its own request only.
   */
  public tryResolve(packet: Packet): boolean {
    for (const waiter of Array.from(this._waiters)) {
      let matches: boolean;
      try {
        matches = waiter.matches(packet);
      } catch (err) {
        waiter.reject(
          err instanceof NalixStatus
            ? err
            : new NalixStatus(StatusCode.INTERNAL, `The request predicate failed: ${(err as Error)?.message ?? String(err)}`)
        );
        continue;
      }
      if (matches) {
        waiter.resolve(packet);
        return true;
      }
    }
    return false;
  }

  /**
   * Cancels a specific in-flight pending request without disturbing other requests.
   */
  public cancel(sequenceId: number, status: NalixStatus): boolean {
    for (const waiter of this._waiters) {
      if (waiter.sequenceId === sequenceId) {
        waiter.reject(status);
        return true;
      }
    }
    return false;
  }

  /**
   * Rejects the pending request sent with `sequenceId` and `opcode`, if any.
   * Used for server FAIL directives, which echo the request's sequence ID and carry its opcode in Arg0;
   * `opcode` 0 means the server stated none, so the sequence ID decides alone.
   */
  public rejectFor(sequenceId: number, opcode: number, status: NalixStatus): boolean {
    for (const waiter of this._waiters) {
      if (waiter.sequenceId === sequenceId && (opcode === 0 || waiter.opcode === opcode)) {
        waiter.reject(status);
        return true;
      }
    }
    return false;
  }

  /**
   * Aborts all pending requests with the specified error status (e.g. on disconnect).
   */
  public drain(status: NalixStatus): void {
    for (const waiter of Array.from(this._waiters)) {
      waiter.reject(status);
    }
  }
}
