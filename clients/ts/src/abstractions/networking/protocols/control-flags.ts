/**
 * Bit flags carried by a SYSTEM_DIRECTIVE (wire type: uint8).
 * Matches Nalix.Abstractions.Networking.Protocols.ControlFlags.
 */
export enum ControlFlags {
  NONE = 0,
  IS_TRANSIENT = 1 << 0,
  IS_AUTHRELATED = 1 << 1,
  HAS_REDIRECT = 1 << 2,
  SLOW_DOWN = 1 << 3,
}
