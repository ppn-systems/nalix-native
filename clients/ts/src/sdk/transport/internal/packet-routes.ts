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
  private readonly _routes: Set<PacketRoute> = new Set();

  /** Registers a route and returns how to remove it. */
  public add(route: PacketRoute): () => void {
    this._routes.add(route);
    return () => void this._routes.delete(route);
  }

  /** Delivers a packet. Returns true when a stream took it, so that nobody else should see it. */
  public deliver(packet: Packet): boolean {
    const routes = [...this._routes];
    if (routes.some((r) => r.request?.sequenceId === packet.sequenceId && r.accept(packet))) {
      return true;
    }
    routes.filter((r) => !r.request).forEach((r) => r.accept(packet));
    return false;
  }

  /** Ends the stream that answers this request. `opcode` 0 or left out: the sequence ID decides alone. */
  public fail(sequenceId: number, reason: NalixStatus, opcode: number = 0): boolean {
    for (const route of this._routes) {
      if (sequenceId !== 0 && route.request?.sequenceId === sequenceId && (opcode === 0 || route.request.opcode === opcode)) {
        this._routes.delete(route);
        route.end(reason);
        return true;
      }
    }
    return false;
  }

  public failAll(reason: NalixStatus): void {
    this.end([...this._routes], reason);
  }

  /** Ends the streams. Channels and waitFor() go on. */
  public failRequests(reason: NalixStatus): void {
    this.end([...this._routes].filter((r) => r.request), reason);
  }

  private end(routes: PacketRoute[], reason: NalixStatus): void {
    routes.forEach((r) => this._routes.delete(r));
    routes.forEach((r) => r.end(reason));
  }
}
