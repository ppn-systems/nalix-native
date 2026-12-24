import { HandshakeOptions, HandshakeResult, INegotiationChannel } from '../i-transport-session.js';
import { ClientHandshake } from '../internal/client-handshake.js';

/**
 * Performs the authenticated X25519 handshake on a connected channel. See ClientHandshake for the exchange.
 * Matches HandshakeExtensions.HandshakeAsync in the C# SDK.
 */
export async function performHandshake(
  channel: INegotiationChannel,
  options?: HandshakeOptions
): Promise<HandshakeResult> {
  const handshake = new ClientHandshake(channel, options);
  try {
    return await handshake.run();
  } finally {
    handshake.dispose();
  }
}
