/**
 * Cipher suite types matching Nalix.Abstractions.Security.CipherSuiteType.
 */
export enum CipherSuiteType {
  None = 0,
  Salsa20 = 3,
  Chacha20 = 4,
  Salsa20Poly1305 = 7,
  Chacha20Poly1305 = 8,
}
