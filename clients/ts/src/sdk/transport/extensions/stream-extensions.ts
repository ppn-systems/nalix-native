import {
  Packet,
  PacketMessage,
  PacketOf,
  PacketSource,
  PacketType,
  readPacket,
  readerOf,
  toPacket,
} from '../../../abstractions/networking/packets/index.js';
import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';
import { CollectOptions, CompositeOptions, StreamOptions, WaitOptions } from '../../options/stream-options.js';
import { abortable, onAbort, throwIfAborted } from '../internal/abort.js';
import { AsyncQueue } from '../internal/async-queue.js';
import { PacketRoutes } from '../internal/packet-routes.js';

/** What a streamed request needs from the session. */
export interface StreamHost {
  readonly routes: PacketRoutes;
  readonly requestTimeoutMs: number;
  waitUntilReady(timeoutMs: number, signal?: AbortSignal): Promise<void>;
  nextSequenceId(): number;
  send(packet: Packet, encrypt: boolean | undefined): void;
}

/** Tuple of the items of each packet class in a tuple of classes. */
export type StreamItems<S extends readonly PacketType<unknown>[]> = {
  -readonly [K in keyof S]: S[K] extends PacketType<infer T> ? T[] : never;
};

/** Sends a request and queues every reply with one of the opcodes until `remove` is called or the signal aborted. */
async function open(
  host: StreamHost,
  request: Packet | PacketMessage,
  opcodes: readonly number[],
  options: { encrypt?: boolean; signal?: AbortSignal },
  readyTimeoutMs: number,
  sequenceId?: number
): Promise<{ queue: AsyncQueue<Packet>; remove: () => void }> {
  await abortable(host.waitUntilReady(readyTimeoutMs, options.signal), options.signal);
  throwIfAborted(options.signal);

  const source = toPacket(request);
  const { opcode, flags, priority } = source;
  // The caller's packet is not stamped: sending the same object again must get a new sequence ID.
  const packet = Packet.create(opcode, source.payload, {
    flags,
    priority,
    sequenceId: (sequenceId ?? source.sequenceId) || host.nextSequenceId(),
  });
  const queue = new AsyncQueue<Packet>();
  let stopListening: () => void = () => {};
  const removeRoute = host.routes.add({
    request: packet,
    accept: (reply) => {
      const wanted = opcodes.includes(reply.opcode);
      if (wanted) {
        queue.push(reply);
      }
      return wanted;
    },
    end: (reason) => {
      stopListening();
      queue.end(reason);
    },
  });
  // Both at once, because whoever reads the queue may not come back.
  stopListening = onAbort(options.signal, (status) => {
    removeRoute();
    queue.end(status);
  });
  const remove = () => {
    stopListening();
    removeRoute();
  };
  try {
    host.send(packet, options.encrypt);
  } catch (err) {
    remove();
    throw err;
  }
  return { queue, remove };
}

function endTest<T>(isEnd: ((item: T) => boolean) | undefined): (item: T) => boolean {
  return (item) => {
    const end = isEnd ? isEnd(item) : (item as { isEndOfStream?: unknown }).isEndOfStream;
    if (typeof end !== 'boolean') {
      throw new NalixStatus(StatusCode.INVALID_ARGUMENT, 'The items have no isEndOfStream field: pass isEnd');
    }
    return end;
  };
}

/** An end mark that carries no item. Matches IPacketStreamTerminator: the server ends an empty stream with one. */
function isTerminator(item: unknown): boolean {
  return (item as { isTerminator?: unknown }).isTerminator === true;
}

/**
 * Sends a request and yields the packets that answer it up to the last one. Nothing is sent before the first item is
 * asked for. Counterpart of StreamExtensions.StreamAsync.
 */
export async function* stream<S extends PacketSource>(
  host: StreamHost,
  request: Packet | PacketMessage,
  source: S,
  options: StreamOptions<PacketOf<S>> = {}
): AsyncGenerator<PacketOf<S>, void, void> {
  const type = readerOf(source);
  const isLast = endTest(options.isEnd);
  const { queue, remove } = await open(host, request, [type.OPCODE], options, host.requestTimeoutMs);
  const wait: WaitOptions = { timeoutMs: options.inactivityTimeoutMs, signal: options.signal };
  try {
    for (let last = false; !last; ) {
      const item = readPacket(type, await queue.read(wait));
      last = isLast(item); // before the caller can change it
      yield item;
    }
  } finally {
    remove();
  }
}

/**
 * Receives a whole stream, repeating the request when it did not complete in time. Every attempt gets a sequence ID
 * of its own, so packets of an abandoned one cannot mix in. A last packet with `isTerminator` set is not an item and
 * is left out. Matches StreamExtensions.CollectStreamAsync.
 */
export async function collectStream<S extends PacketSource>(
  host: StreamHost,
  request: Packet | PacketMessage,
  source: S,
  options: CollectOptions<PacketOf<S>> = {}
): Promise<PacketOf<S>[]> {
  const { timeoutMs = 9000, maxAttempts = 2, signal } = options;
  if (!(timeoutMs >= 0) || !(maxAttempts >= 1)) {
    throw new NalixStatus(StatusCode.INVALID_ARGUMENT, 'timeoutMs must be >= 0 and maxAttempts >= 1');
  }
  const type = readerOf(source);
  const isLast = endTest(options.isEnd);

  for (let attempt = 1; ; attempt++) {
    const clock = new Countdown(timeoutMs);
    const { queue, remove } = await open(host, request, [type.OPCODE], options, host.requestTimeoutMs, 0);
    let timedOut = false;
    try {
      const items: PacketOf<S>[] = [];
      for (;;) {
        const packet = await queue.read({ timeoutMs: clock.left(), signal }).catch((err: NalixStatus) => {
          timedOut = err.code === StatusCode.DEADLINE_EXCEEDED && err.details?.advice === undefined;
          throw err;
        });
        const item = readPacket(type, packet);
        const last = isLast(item);
        if (!last || !isTerminator(item)) {
          items.push(item);
        }
        if (last) {
          return items;
        }
      }
    } catch (err) {
      if (!timedOut || attempt >= maxAttempts) {
        throw err;
      }
    } finally {
      remove();
    }
  }
}

/**
 * Sends a request that is answered by one header and several streams, in any order. The items need an
 * `isEndOfStream` field. Matches HeaderStreamExtensions.RequestWithStreamAsync.
 */
export async function requestWithStreams<H, S extends readonly PacketType<unknown>[]>(
  host: StreamHost,
  request: Packet | PacketMessage,
  headerType: PacketType<H>,
  itemTypes: S,
  options: CompositeOptions = {}
): Promise<{ header: H; items: StreamItems<S> }> {
  const { timeoutMs = 15_000, signal } = options;
  const isLast = endTest<unknown>(undefined);
  const parts = itemTypes.map((type) => ({ type, items: [] as unknown[], ended: false }));
  let header: { value: H } | null = null;

  const opcodes = [headerType, ...itemTypes].map((t) => t.OPCODE);
  const { queue, remove } = await open(host, request, opcodes, options, timeoutMs);
  try {
    // What is waited for: the header, then each stream in turn. Its time starts when it is its turn.
    const progress = () => {
      const open = parts.findIndex((p) => !p.ended);
      return header === null ? 0 : 1 + (open < 0 ? parts.length : open);
    };
    let clock = new Countdown(timeoutMs);
    for (let reached = 0; reached <= parts.length; ) {
      const packet = await queue.read({ timeoutMs: clock.left(), signal });
      if (packet.opcode === headerType.OPCODE) {
        header ??= { value: readPacket(headerType, packet) };
      } else {
        const part = parts.find((p) => p.type.OPCODE === packet.opcode);
        if (part && !part.ended) {
          const item = readPacket(part.type, packet);
          part.ended = isLast(item);
          if (!part.ended || !isTerminator(item)) {
            part.items.push(item);
          }
        }
      }
      if (progress() > reached) {
        reached = progress();
        clock = new Countdown(timeoutMs);
      }
    }
    return { header: header!.value, items: parts.map((p) => p.items) as StreamItems<S> };
  } finally {
    remove();
  }
}

/** Time left of a budget, in the form the waiting calls take. */
class Countdown {
  private readonly _until: number;

  constructor(private readonly _budgetMs: number) {
    this._until = performance.now() + _budgetMs;
  }

  /** At least a moment once the time is up, because 0 stands for no limit. */
  public left(): number {
    return this._budgetMs === 0 ? 0 : Math.max(1, this._until - performance.now());
  }
}
