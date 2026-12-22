import { ProtocolReason } from '../../../../abstractions/networking/protocols/index.js';
import { NalixStatus, NalixStatusDetails, StatusCode } from '../../../../abstractions/nalix-status.js';

/**
 * Upper bound for the WebSocket closing handshake started by disconnect(): the close frame is sent and the
 * session waits this long for the peer's close frame. Same bound as the Nalix host (ppn-systems/nalix#519).
 */
export const CLOSE_HANDSHAKE_TIMEOUT_MS = 2000;

/** How the last WebSocket connection of a session ended. */
export interface WebSocketCloseInfo {
  /** RFC 6455 close code (1005 when the peer sent none, 1006 when the connection dropped without a close frame). */
  code: number;
  reason: string;
  wasClean: boolean;
  /** True when this side started the close (disconnect()/close()). */
  initiatedByClient: boolean;
}

/**
 * Status for each close code that says more than "the peer closed".
 * Nalix hosts send a close frame instead of dropping the socket (ppn-systems/nalix#519): 1000 for a normal
 * close, 1001 when the host shuts down (#534, #544) and 1009 when a message exceeds the host's limit.
 */
const CLOSE_CODES: ReadonlyMap<number, { status: StatusCode; details: NalixStatusDetails; note?: string }> = new Map([
  [
    1001,
    {
      status: StatusCode.UNAVAILABLE,
      details: { reason: ProtocolReason.SERVER_SHUTDOWN, transient: true },
      note: '; the server is shutting down',
    },
  ],
  [1006, { status: StatusCode.UNAVAILABLE, details: { reason: ProtocolReason.CONNECTION_RESET, transient: true } }],
  [1008, { status: StatusCode.PERMISSION_DENIED, details: { reason: ProtocolReason.FORBIDDEN } }],
  [1009, { status: StatusCode.RESOURCE_EXHAUSTED, details: { reason: ProtocolReason.MESSAGE_TOO_LARGE } }],
  [1011, { status: StatusCode.INTERNAL, details: { reason: ProtocolReason.INTERNAL_ERROR } }],
]);

/** Maps a WebSocket close to the status that pending requests are rejected with. */
export function closeToStatus(info: WebSocketCloseInfo): NalixStatus {
  const known = CLOSE_CODES.get(info.code);
  const text = `WebSocket session closed (close status ${info.code}${info.reason ? `: ${info.reason}` : ''})`;
  return new NalixStatus(known?.status ?? StatusCode.UNAVAILABLE, `${text}${known?.note ?? ''}`, {
    closeCode: info.code,
    closeReason: info.reason,
    ...(known?.details ?? { reason: ProtocolReason.REMOTE_CLOSED }),
  });
}
