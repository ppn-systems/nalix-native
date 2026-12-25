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

interface Entry extends PendingWaiter {
  /** Position in the order of registration. */
  readonly order: number;
  /** Sees every packet, not only those with its sequence ID. */
  readonly seesAll: boolean;
}

/**
 * Manages in-flight correlated request-response transactions.
 * Counterpart of Nalix.SDK.Transport.Internal.PendingRequestTable: registering awaiters, matching incoming responses,
 * enforcing request deadlines/timeouts, and draining pending requests upon connection teardown.
 */
export class PendingRequestManager {
  // Found by sequence ID, so that a reply costs the same however many requests are in flight.
  private readonly _bySequence: Map<number, Entry[]> = new Map();
  // Those that have to be asked about every packet.
  private readonly _seeingAll: Set<Entry> = new Set();
  private _count: number = 0;
  private _registered: number = 0;

  /**
   * Gets the number of currently active pending requests.
   */
  public get count(): number {
    return this._count;
  }

  /**
   * Registers a new pending request waiter with an automatic timeout deadline. A `timeoutMs` of 0 sets none.
   * `predicate` replaces the match by sequence ID. `replyOpcode` adds to it: only a packet with that opcode answers.
   */
  public register(
    sequenceId: number,
    opcode: number,
    timeoutMs: number,
    predicate?: (packet: Packet) => boolean,
    signal?: AbortSignal,
    replyOpcode?: number
  ): Promise<Packet> {
    return new Promise<Packet>((resolve, reject) => {
      let stopListening: () => void = () => {};
      const settle = () => {
        stopTimer();
        stopListening();
        this.remove(waiter);
      };
      const stopTimer = startTimer(timeoutMs || Number.POSITIVE_INFINITY, () =>
        waiter.reject(
          new NalixStatus(
            StatusCode.DEADLINE_EXCEEDED,
            `Request opcode 0x${opcode.toString(16)} (seq ${sequenceId}) timed out after ${timeoutMs}ms`
          )
        )
      );

      const waiter: Entry = {
        sequenceId,
        opcode,
        order: this._registered++,
        seesAll: predicate !== undefined,
        matches: (incoming: Packet) => {
          if (replyOpcode !== undefined && incoming.header.opcode !== replyOpcode) {
            return false;
          }
          if (predicate) {
            return predicate(incoming);
          }
          // A SYSTEM_DIRECTIVE echoing the sequence ID is a verdict on the request, not its reply;
          // FAIL directives are handled before this matcher runs.
          const isVerdict =
            incoming.header.opcode === ProtocolOpCode.SYSTEM_DIRECTIVE &&
            opcode !== ProtocolOpCode.SYSTEM_DIRECTIVE &&
            replyOpcode === undefined;
          if (isVerdict) {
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

      this.add(waiter);
      stopListening = onAbort(signal, waiter.reject);
    });
  }

  /**
   * Attempts to match and resolve an incoming packet against active pending requests.
   * Returns true if a matching waiter was found and resolved; false otherwise. The one registered first wins.
   * A predicate that throws fails its own request only.
   */
  public tryResolve(packet: Packet): boolean {
    for (const waiter of this.candidates(packet.header.sequenceId)) {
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
    return this.rejectFor(sequenceId, 0, status);
  }

  /**
   * Rejects the pending request sent with `sequenceId` and `opcode`, if any.
   * Used for server FAIL directives, which echo the request's sequence ID and carry its opcode in Arg0;
   * `opcode` 0 means the server stated none, so the sequence ID decides alone.
   */
  public rejectFor(sequenceId: number, opcode: number, status: NalixStatus): boolean {
    const waiter = this._bySequence.get(sequenceId)?.find((w) => opcode === 0 || w.opcode === opcode);
    waiter?.reject(status);
    return waiter !== undefined;
  }

  /**
   * Aborts all pending requests with the specified error status (e.g. on disconnect).
   */
  public drain(status: NalixStatus): void {
    for (const waiter of [...this._bySequence.values()].flat().sort((a, b) => a.order - b.order)) {
      waiter.reject(status);
    }
  }

  private add(waiter: Entry): void {
    this._count++;
    if (waiter.seesAll) {
      this._seeingAll.add(waiter);
    }
    const same = this._bySequence.get(waiter.sequenceId);
    if (same) {
      same.push(waiter);
    } else {
      this._bySequence.set(waiter.sequenceId, [waiter]);
    }
  }

  private remove(waiter: Entry): void {
    const same = this._bySequence.get(waiter.sequenceId);
    const index = same?.indexOf(waiter) ?? -1;
    if (!same || index < 0) {
      return; // settled already
    }
    this._count--;
    this._seeingAll.delete(waiter);
    if (same.length === 1) {
      this._bySequence.delete(waiter.sequenceId);
    } else {
      same.splice(index, 1);
    }
  }

  /** The waiters a packet can answer, in the order they were registered. */
  private candidates(sequenceId: number): Entry[] {
    const own = (this._bySequence.get(sequenceId) ?? []).filter((w) => !w.seesAll);
    return this._seeingAll.size === 0 ? own : [...this._seeingAll, ...own].sort((a, b) => a.order - b.order);
  }
}
