import { Packet } from '../../../abstractions/networking/packets/index.js';
import { NalixStatus } from '../../../abstractions/nalix-status.js';
import { ConnectivityState } from '../connectivity-state.js';

export type PacketCallback = (packet: Packet) => void;
export type StateCallback = (state: ConnectivityState) => void;
/** Receives inbound frames that could not be decoded (bad decrypt, bad decompress, malformed). */
export type ErrorCallback = (error: NalixStatus) => void;

/** Receives why a connection ended; CANCELLED when that was asked for. */
export type DisconnectedCallback = (reason: NalixStatus) => void;

/** Runs when the session is authenticated and usable: after a handshake, a resume or a completed reconnect. */
export type ReadyCallback = () => void;

/**
 * Handle returned by subscription methods allowing callers to detach their listeners.
 */
export interface Subscription {
  unsubscribe(): void;
}

/** Calls every listener; one that throws does not keep the others from running. */
function invokeAll<A extends unknown[]>(listeners: Iterable<(...args: A) => void>, ...args: A): void {
  for (const listener of listeners) {
    try {
      listener(...args);
    } catch {
      // A listener's failure is its own; it must not break dispatch.
    }
  }
}

function addTo<T>(set: Set<T>, callback: T): Subscription {
  set.add(callback);
  return { unsubscribe: () => void set.delete(callback) };
}

/**
 * Stores the session's listeners and dispatches events to them.
 * Counterpart of Nalix.SDK.Transport.Internal.SessionEventDispatcher.
 */
export class SubscriptionManager {
  private readonly _packetListeners: Set<PacketCallback> = new Set();
  private readonly _stateListeners: Set<StateCallback> = new Set();
  private readonly _opcodeListeners: Map<number, Set<PacketCallback>> = new Map();
  private readonly _errorListeners: Set<ErrorCallback> = new Set();
  private readonly _readyListeners: Set<ReadyCallback> = new Set();
  private readonly _disconnectedListeners: Set<DisconnectedCallback> = new Set();

  /** Subscribes to inbound frame decode failures. */
  public subscribeError(callback: ErrorCallback): Subscription {
    return addTo(this._errorListeners, callback);
  }

  /** Subscribes to all incoming packets. */
  public subscribePacket(callback: PacketCallback): Subscription {
    return addTo(this._packetListeners, callback);
  }

  /** Subscribes to connectivity state transitions. */
  public subscribeState(callback: StateCallback): Subscription {
    return addTo(this._stateListeners, callback);
  }

  /** Subscribes to the session becoming authenticated and usable. */
  public subscribeReady(callback: ReadyCallback): Subscription {
    return addTo(this._readyListeners, callback);
  }

  /** Subscribes to connections ending. */
  public subscribeDisconnected(callback: DisconnectedCallback): Subscription {
    return addTo(this._disconnectedListeners, callback);
  }

  /** Subscribes to packets matching a specific OpCode. */
  public subscribeOpcode(opcode: number, callback: PacketCallback): Subscription {
    let set = this._opcodeListeners.get(opcode);
    if (!set) {
      set = new Set();
      this._opcodeListeners.set(opcode, set);
    }
    set.add(callback);
    return {
      unsubscribe: () => {
        const listeners = this._opcodeListeners.get(opcode);
        if (listeners?.delete(callback) && listeners.size === 0) {
          this._opcodeListeners.delete(opcode);
        }
      },
    };
  }

  /** Dispatches an incoming packet to OpCode subscribers, then to global listeners. */
  public dispatchPacket(packet: Packet): void {
    invokeAll(this._opcodeListeners.get(packet.header.opcode) ?? [], packet);
    invokeAll(this._packetListeners, packet);
  }

  public dispatchState(state: ConnectivityState): void {
    invokeAll(this._stateListeners, state);
  }

  public dispatchError(error: NalixStatus): void {
    invokeAll(this._errorListeners, error);
  }

  public dispatchReady(): void {
    invokeAll(this._readyListeners);
  }

  public dispatchDisconnected(reason: NalixStatus): void {
    invokeAll(this._disconnectedListeners, reason);
  }

  /** Clears all active subscriptions. */
  public clear(): void {
    this._packetListeners.clear();
    this._stateListeners.clear();
    this._opcodeListeners.clear();
    this._errorListeners.clear();
    this._readyListeners.clear();
    this._disconnectedListeners.clear();
  }
}
