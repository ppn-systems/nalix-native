import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';
import { WaitOptions } from '../../options/stream-options.js';
import { onAbort } from './abort.js';

interface Reader<T> {
  resolve(item: T): void;
  reject(error: NalixStatus): void;
}

/** Items between the socket, which must not wait, and whoever reads them. */
export class AsyncQueue<T> {
  private readonly _items: T[] = [];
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
    if (this._items.length >= this._capacity) {
      this._items.shift();
    }
    this._items.push(item);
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
    if (this._items.length === 0 && this._ended) {
      throw this._ended;
    }
    return this._items.shift();
  }

  public read(options?: WaitOptions): Promise<T> {
    return new Promise<T>((resolve, reject) => {
      if (this._items.length > 0) {
        resolve(this._items.shift()!);
        return;
      }
      if (this._ended) {
        reject(this._ended);
        return;
      }

      let timer: ReturnType<typeof setTimeout> | undefined;
      let stopListening: () => void = () => {};
      const settle = () => {
        clearTimeout(timer);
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
      const timeoutMs = options?.timeoutMs ?? 0;
      if (timeoutMs > 0) {
        timer = setTimeout(
          () => giveUp(new NalixStatus(StatusCode.DEADLINE_EXCEEDED, `No packet arrived within ${Math.round(timeoutMs)}ms`)),
          timeoutMs
        );
      }
      stopListening = onAbort(options?.signal, giveUp);
    });
  }
}
