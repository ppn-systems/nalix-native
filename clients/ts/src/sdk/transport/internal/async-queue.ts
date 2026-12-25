import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';
import { WaitOptions } from '../../options/stream-options.js';
import { onAbort, throwIfAborted } from './abort.js';
import { startTimer } from './timer.js';

interface Reader<T> {
  resolve(item: T): void;
  reject(error: NalixStatus): void;
}

/** Items between the socket, which must not wait, and whoever reads them. */
export class AsyncQueue<T> {
  private _items: (T | undefined)[] = [];
  private _head: number = 0; // items before it are taken: shift() moves all that are left when there are many
  private readonly _readers: Reader<T>[] = [];
  private _ended: NalixStatus | null = null;

  constructor(private readonly _capacity: number = Number.POSITIVE_INFINITY) {}

  public push(item: T): void {
    if (this._ended) {
      return;
    }
    const reader = this._readers.shift();
    if (reader) {
      reader.resolve(item);
      return;
    }
    if (this.size >= this._capacity) {
      this.take();
    }
    this._items.push(item);
  }

  private get size(): number {
    return this._items.length - this._head;
  }

  private take(): T | undefined {
    if (this.size === 0) {
      return undefined;
    }
    const item = this._items[this._head];
    this._items[this._head++] = undefined;
    if (this._head >= 32 && this._head * 2 >= this._items.length) {
      this._items = this._items.slice(this._head);
      this._head = 0;
    }
    return item;
  }

  /** Nothing more will come. What is waiting can still be read. */
  public end(reason: NalixStatus): void {
    this._ended ??= reason;
    for (const reader of this._readers.splice(0)) {
      reader.reject(this._ended);
    }
  }

  /** An item that has already arrived. Throws once the queue has ended and is empty. */
  public tryRead(): T | undefined {
    if (this.size === 0 && this._ended) {
      throw this._ended;
    }
    return this.take();
  }

  public read(options?: WaitOptions): Promise<T> {
    return new Promise<T>((resolve, reject) => {
      throwIfAborted(options?.signal); // also when an item is there: it stays for the next reader
      if (this.size > 0) {
        resolve(this.take()!);
        return;
      }
      if (this._ended) {
        reject(this._ended);
        return;
      }

      let stopListening: () => void = () => {};
      const settle = () => {
        stopTimer();
        stopListening();
      };
      const reader: Reader<T> = {
        resolve: (item) => (settle(), resolve(item)),
        reject: (error) => (settle(), reject(error)),
      };
      const giveUp = (error: NalixStatus) => {
        const index = this._readers.indexOf(reader);
        if (index >= 0) {
          this._readers.splice(index, 1);
        }
        reader.reject(error);
      };

      this._readers.push(reader);
      const timeoutMs = options?.timeoutMs || Number.POSITIVE_INFINITY;
      const stopTimer = startTimer(timeoutMs, () =>
        giveUp(new NalixStatus(StatusCode.DEADLINE_EXCEEDED, `No packet arrived within ${Math.round(timeoutMs)}ms`))
      );
      stopListening = onAbort(options?.signal, giveUp);
    });
  }
}
