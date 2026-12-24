import { Packet } from '../../../abstractions/networking/packets/index.js';
import { NalixStatus } from '../../../abstractions/nalix-status.js';

/** A place packets go to besides the pending requests and the subscribers. */
export interface PacketRoute {
  /** Takes a packet if it wants it. */
  accept(packet: Packet): boolean;
  /** The connection ended or the server refused the request. */
  end(reason: NalixStatus): void;
  /** Set when the route takes the replies to a request for itself. */
  readonly request?: { readonly sequenceId: number; readonly opcode: number };
}

/** Hands packets that answer no single-reply request to streams, channels and waitFor(). */
export class PacketRoutes {
  // Streams by the sequence ID of their request, so that a packet is not offered to those of other requests.
  private readonly _streams: Map<number, PacketRoute[]> = new Map();
  private readonly _listeners: Set<PacketRoute> = new Set();

  /** Registers a route and returns how to remove it. */
  public add(route: PacketRoute): () => void {
    if (!route.request) {
      this._listeners.add(route);
      return () => void this._listeners.delete(route);
    }
    const { sequenceId } = route.request;
    // Replaced instead of changed: a route may go while a packet is being delivered.
    this._streams.set(sequenceId, [...(this._streams.get(sequenceId) ?? []), route]);
    return () => this.removeStream(sequenceId, route);
  }

  /** Delivers a packet. Returns true when a stream took it, so that nobody else should see it. */
  public deliver(packet: Packet): boolean {
    if (this._streams.get(packet.sequenceId)?.some((r) => r.accept(packet))) {
      return true;
    }
    if (this._listeners.size > 0) {
      [...this._listeners].forEach((r) => r.accept(packet));
    }
    return false;
  }

  /** Ends the stream that answers this request. `opcode` 0 or left out: the sequence ID decides alone. */
  public fail(sequenceId: number, reason: NalixStatus, opcode: number = 0): boolean {
    const route = this._streams.get(sequenceId)?.find((r) => opcode === 0 || r.request!.opcode === opcode);
    if (sequenceId === 0 || !route) {
      return false;
    }
    this.removeStream(sequenceId, route);
    route.end(reason);
    return true;
  }

  public failAll(reason: NalixStatus): void {
    const listeners = [...this._listeners];
    this._listeners.clear();
    this.failRequests(reason);
    listeners.forEach((r) => r.end(reason));
  }

  /** Ends the streams. Channels and waitFor() go on. */
  public failRequests(reason: NalixStatus): void {
    const streams = [...this._streams.values()].flat();
    this._streams.clear();
    streams.forEach((r) => r.end(reason));
  }

  private removeStream(sequenceId: number, route: PacketRoute): void {
    const left = this._streams.get(sequenceId)?.filter((r) => r !== route) ?? [];
    if (left.length > 0) {
      this._streams.set(sequenceId, left);
    } else {
      this._streams.delete(sequenceId);
    }
  }
}
