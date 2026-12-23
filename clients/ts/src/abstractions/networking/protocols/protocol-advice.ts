/**
 * Client action a server recommends in a SYSTEM_DIRECTIVE (wire type: uint8).
 * Matches Nalix.Abstractions.Networking.Protocols.ProtocolAdvice.
 */
export enum ProtocolAdvice {
  NONE = 0,
  RETRY = 1,
  BACKOFF_RETRY = 2,
  DO_NOT_RETRY = 3,
  REAUTHENTICATE = 4,
  SLOW_DOWN = 5,
  RECONNECT = 6,
  FIX_AND_RETRY = 7,
}
