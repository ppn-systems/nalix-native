import { PacketOf, PacketSource, readPacket, readerOf } from '../../../abstractions/networking/packets/index.js';
import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';
import { ChannelOptions, WaitOptions } from '../../options/stream-options.js';
import { onAbort } from '../internal/abort.js';
import { AsyncQueue } from '../internal/async-queue.js';
import { PacketRoutes } from '../internal/packet-routes.js';

/**
 * Pushed packets, queued until they are read:
 *
 * @example
 * for await (const message of session.channel(ChatMessage)) { ... }
 *
 * It ends when the connection does, which makes the loop throw; subscribe again after a reconnect. Leaving the loop
 * closes the channel. Counterpart of ChannelExtensions.SubscribeChannel.
 */
export interface PacketChannel<T> extends AsyncIterable<T> {
  /** The next packet. Rejects with DEADLINE_EXCEEDED after `timeoutMs`. */
  receive(options?: WaitOptions): Promise<T>;
  /** A packet that has already arrived, or undefined. */
  tryReceive(): T | undefined;
  /** Stops receiving. */
  close(): void;
}

/** What these exchanges need from the session. */
export interface RouteHost {
  readonly isConnected: boolean;
  readonly routes: PacketRoutes;
  reportError(error: NalixStatus): void;
}

export function openChannel<S extends PacketSource>(
  host: RouteHost,
  source: S,
  options: ChannelOptions = {}
): PacketChannel<PacketOf<S>> {
  const { capacity } = options;
  if (capacity !== undefined && !(capacity >= 1)) {
    throw new NalixStatus(StatusCode.INVALID_ARGUMENT, `capacity must be >= 1, got ${capacity}`);
  }
  const type = readerOf(source);
  const queue = new AsyncQueue<PacketOf<S>>(capacity);
  const remove = host.routes.add({
    accept: (packet) => {
      if (packet.opcode !== type.OPCODE) {
        return false;
      }
      try {
        queue.push(readPacket(type, packet));
      } catch (err) {
        host.reportError(err as NalixStatus); // one bad packet does not end the channel
      }
      return true;
    },
    end: (reason) => {
      stopListening();
      queue.end(reason);
    },
  });
  const finish = (reason: NalixStatus) => {
    remove();
    stopListening();
    queue.end(reason);
  };
  let stopListening: () => void = () => {};
  stopListening = onAbort(options.signal, finish);

  let closed = false;
  const channel: PacketChannel<PacketOf<S>> = {
    receive: (wait) => queue.read(wait),
    tryReceive: () => queue.tryRead(),
    close: () => {
      closed = true;
      finish(new NalixStatus(StatusCode.CANCELLED, 'The channel is closed'));
    },
    async *[Symbol.asyncIterator]() {
      try {
        for (;;) {
          yield await queue.read();
        }
      } catch (err) {
        if (!closed) {
          throw err;
        }
      } finally {
        channel.close();
      }
    },
  };
  return channel;
}

/** Waits for one pushed packet. Counterpart of ControlExtensions.AwaitPacketAsync. */
export async function waitFor<S extends PacketSource>(
  host: RouteHost,
  source: S,
  matches: (item: PacketOf<S>) => boolean,
  options?: WaitOptions
): Promise<PacketOf<S>> {
  if (!host.isConnected) {
    throw new NalixStatus(StatusCode.UNAVAILABLE, 'Session is not connected');
  }
  const type = readerOf(source);
  const queue = new AsyncQueue<PacketOf<S>>();
  const remove = host.routes.add({
    accept: (packet) => {
      if (packet.opcode !== type.OPCODE) {
        return false;
      }
      try {
        const item = readPacket(type, packet);
        if (matches(item)) {
          queue.push(item);
        }
      } catch (err) {
        queue.end(err instanceof NalixStatus ? err : new NalixStatus(StatusCode.INTERNAL, String(err)));
      }
      return true;
    },
    end: (reason) => queue.end(reason),
  });
  try {
    return await queue.read(options);
  } finally {
    remove();
  }
}
