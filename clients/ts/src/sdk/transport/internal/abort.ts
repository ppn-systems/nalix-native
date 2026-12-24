import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';

export function cancelled(): NalixStatus {
  return new NalixStatus(StatusCode.CANCELLED, 'The operation was aborted');
}

export function throwIfAborted(signal: AbortSignal | undefined): void {
  if (signal?.aborted) {
    throw cancelled();
  }
}

/** Runs `callback` when `signal` is aborted, at once if it already is. Returns how to stop listening. */
export function onAbort(signal: AbortSignal | undefined, callback: (status: NalixStatus) => void): () => void {
  if (!signal) {
    return () => {};
  }
  const listener = () => callback(cancelled());
  if (signal.aborted) {
    listener();
    return () => {};
  }
  signal.addEventListener('abort', listener, { once: true });
  return () => signal.removeEventListener('abort', listener);
}

/** `work`, unless `signal` is aborted first. */
export function abortable<T>(work: Promise<T>, signal: AbortSignal | undefined): Promise<T> {
  if (!signal) {
    return work;
  }
  return new Promise<T>((resolve, reject) => {
    const stop = onAbort(signal, reject);
    work.then(resolve, reject).finally(stop);
  });
}
