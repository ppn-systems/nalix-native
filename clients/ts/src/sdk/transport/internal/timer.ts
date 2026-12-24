/** Longest delay a JavaScript timer takes. It fires at once for anything above. */
const MAX_DELAY_MS = 2 ** 31 - 1;

/** Runs `callback` after `delayMs`, which may be of any length; never for Infinity. Returns how to cancel it. */
export function startTimer(delayMs: number, callback: () => void): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const arm = (left: number) => {
    timer =
      left > MAX_DELAY_MS
        ? setTimeout(() => arm(left - MAX_DELAY_MS), MAX_DELAY_MS)
        : setTimeout(callback, left);
  };
  if (delayMs !== Number.POSITIVE_INFINITY) {
    arm(delayMs);
  }
  return () => clearTimeout(timer);
}
