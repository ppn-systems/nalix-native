/**
 * Connectivity states representing the channel lifecycle.
 */
export enum ConnectivityState {
  IDLE = 'IDLE',
  CONNECTING = 'CONNECTING',
  READY = 'READY',
  TRANSIENT_FAILURE = 'TRANSIENT_FAILURE',
  SHUTDOWN = 'SHUTDOWN',
}
