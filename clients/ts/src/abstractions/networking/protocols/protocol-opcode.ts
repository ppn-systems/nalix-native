/**
 * Reserved OpCodes for Nalix system and protocol-level control frames.
 * OpCodes 0x0000..0x00FF are reserved by the Nalix framework.
 * Matches Nalix.Abstractions.Networking.Protocols.ProtocolOpCode.
 */
export enum ProtocolOpCode {
  SESSION_INIT = 0x0000,
  SYSTEM_CONTROL = 0x0001,
  SESSION_SIGNAL = 0x0002,
  SESSION_PROOF = 0x0003,
  SYSTEM_TIMESYNC = 0x0004,
  SESSION_TOFU = 0x0005,
  SESSION_CHALLENGE = 0x0006,
  SESSION_ESTABLISHED = 0x0007,
  SYSTEM_DIRECTIVE = 0x0008,
  SESSION_REKEY = 0x0009,
  POW_CHALLENGE = 0x000A,
  POW_PROOF = 0x000B,
  /** Requests (client) or carries (server) a datagram session ticket over an established stream session. Nalix 14.4.0+. */
  DATAGRAM_TICKET = 0x000C,

  // Extensions (0x00F1..0x00FF)
  /** Server challenge sent on a tunnel data connection; answered with TUNNEL_PROOF. Nalix 14.4.0+. */
  TUNNEL_CHALLENGE = 0x00F1,
  /** Provider proof of possession of the tunnel token, answering TUNNEL_CHALLENGE. Nalix 14.4.0+. */
  TUNNEL_PROOF = 0x00F2,
  TUNNEL_REQUEST = 0x00F3,
  TUNNEL_PROVIDE_ACK = 0x00F4,
  TUNNEL_CONNECT_ACK = 0x00F5,
  TUNNEL_READY = 0x00F6,
  TUNNEL_PROVIDE = 0x00F7,
  TUNNEL_CONNECT = 0x00F8,
  TRAVERSAL_REFLECTOR_INIT = 0x00F9,
  TRAVERSAL_REFLECTOR_ALLOCATED = 0x00FA,
  TRAVERSAL_PEER_SIGNAL = 0x00FB,
  TRAVERSAL_NAT_PROBE_ACK = 0x00FC,
  TRAVERSAL_NAT_PROBE = 0x00FD,
  RUNTIME_OBSERVATION = 0x00FE,
  OBSERVABILITY_ACCESS = 0x00FF,
}
