import { onAbort } from './abort.js';

/**
 * One operation that several callers wait for. A caller whose signal is aborted stops waiting; once the last one has,
 * `signal` is aborted, and the operation has to undo at once what it began.
 */
export class SharedRun<T> {
  private readonly _abort = new AbortController();
  private readonly _result: Promise<T>;
  private _settle!: { resolve(value: T): void; reject(reason: unknown): void };
  private _callers: number = 0;
  private _isOver: boolean = false;

  constructor() {
    this._result = new Promise<T>((resolve, reject) => (this._settle = { resolve, reject }));
  }

  /** Aborted when nobody waits for the result any more, and by stop(). */
  public get signal(): AbortSignal {
    return this._abort.signal;
  }

  /** Whether it is too late to give the run up. */
  public get isOver(): boolean {
    return this._isOver;
  }

  /** Waits for the result. The first caller joins before the work begins: it may lead to others that come and go. */
  public join(signal?: AbortSignal): Promise<T> {
    this._callers++;
    if (!signal) {
      return this._result;
    }
    return new Promise<T>((resolve, reject) => {
      const stopListening = onAbort(signal, (status) => {
        if (this._isOver) {
          return; // the result is on its way
        }
        if (--this._callers === 0) {
          this._abort.abort();
        }
        reject(status);
      });
      this._result.then(resolve, reject).finally(stopListening);
    });
  }

  /** Ends the run for everybody and aborts `signal`. */
  public stop(reason: unknown): void {
    if (!this._isOver) {
      this.fail(reason);
    }
    this._abort.abort();
  }

  /** The work is done, before anybody is told: from here on nobody can give it up. */
  public complete(): void {
    this._isOver = true;
  }

  public succeed(value: T): void {
    this._isOver = true;
    this._settle.resolve(value);
  }

  public fail(reason: unknown): void {
    this._isOver = true;
    this._settle.reject(reason);
  }
}
