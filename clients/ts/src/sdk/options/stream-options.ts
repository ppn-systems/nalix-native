/** Options that every waiting call takes. */
export interface WaitOptions {
  /** Longest wait. Left out or 0, there is no limit. */
  timeoutMs?: number;
  /** Gives up with CANCELLED. */
  signal?: AbortSignal;
}

/** Options of a streamed reply. */
export interface StreamOptions<T> {
  /** Overrides whether the request is encrypted. */
  encrypt?: boolean;
  /**
   * Longest wait for the next item. Left out or 0, the stream waits as long as the session is connected: a server
   * that fails halfway has no way to say so, so set it where that matters.
   */
  inactivityTimeoutMs?: number;
  /** Tells the last item, which is delivered too. Default: its `isEndOfStream` field. */
  isEnd?: (item: T) => boolean;
  /** Ends the stream with CANCELLED. */
  signal?: AbortSignal;
}

/** Options for receiving a whole stream at once. The defaults are those of CollectStreamAsync. */
export interface CollectOptions<T> extends Omit<StreamOptions<T>, 'inactivityTimeoutMs'> {
  /** How long one attempt may take. Default 9000; 0 sets no limit. */
  timeoutMs?: number;
  /** Attempts in all. Only one that timed out is repeated. Default 2. */
  maxAttempts?: number;
}

/** Options of a reply made of a header and several streams. */
export interface CompositeOptions {
  /** Overrides whether the request is encrypted. */
  encrypt?: boolean;
  /** Time the header and each stream get of their own. Default 15000. */
  timeoutMs?: number;
  signal?: AbortSignal;
}

/** Options of a channel. */
export interface ChannelOptions {
  /** When this many packets are waiting the oldest is dropped. Default: no limit. */
  capacity?: number;
  /** Ends the channel with CANCELLED. */
  signal?: AbortSignal;
}
