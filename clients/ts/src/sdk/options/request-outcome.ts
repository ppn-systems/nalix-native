import { NalixStatus, StatusCode } from '../../abstractions/nalix-status.js';

/** How a request ended. `unavailable`: not connected, or the connection was lost before the reply. */
export type RequestOutcomeKind = 'ok' | 'timeout' | 'unavailable' | 'rejected' | 'cancelled' | 'failed';

/** Result of tryRequest(). Matches Nalix.SDK.Options.RequestOutcome. */
export type RequestOutcome<T> =
  | { readonly ok: true; readonly kind: 'ok'; readonly value: T }
  | { readonly ok: false; readonly kind: Exclude<RequestOutcomeKind, 'ok'>; readonly error: NalixStatus };

/** Turns a request into an outcome. Only failures of the operation are caught, not mistakes in calling it. */
export async function toOutcome<T>(request: Promise<T>): Promise<RequestOutcome<T>> {
  try {
    return { ok: true, kind: 'ok', value: await request };
  } catch (error) {
    if (!(error instanceof NalixStatus) || error.code === StatusCode.INVALID_ARGUMENT) {
      throw error;
    }
    return { ok: false, kind: kindOf(error), error };
  }
}

function kindOf(error: NalixStatus): Exclude<RequestOutcomeKind, 'ok'> {
  if (error.details?.advice !== undefined) {
    return 'rejected';
  }
  switch (error.code) {
    case StatusCode.DEADLINE_EXCEEDED:
      return 'timeout';
    case StatusCode.UNAVAILABLE:
      return 'unavailable';
    case StatusCode.CANCELLED:
      return 'cancelled';
    default:
      return 'failed';
  }
}
