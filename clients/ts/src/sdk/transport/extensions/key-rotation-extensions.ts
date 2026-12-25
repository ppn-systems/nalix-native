import { ControlType } from '../../../abstractions/networking/protocols/index.js';
import { CipherSuiteType } from '../../../abstractions/security/cipher-suite-type.js';
import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';
import { createControlPacket, tryDecodeControl } from '../../../codec/protocol-frames/control.js';
import { getAeadSuite } from '../../../codec/security/aead/aead-suite.js';
import { HandshakeX25519 } from '../../../codec/security/handshake-x25519.js';
import { ISecureChannel } from '../i-transport-session.js';

/**
 * Sends a control request under the current key and cipher, applies `switchOver` right after it was written, before
 * any later frame is encrypted, and awaits the acknowledgement.
 *
 * The host switches when it reads the request, so every later frame uses the new setting on both sides. If the frame
 * could not be sent, nothing changes. If the ACK is late or lost, or `signal` aborts the wait for it, the switch is
 * kept: WebSocket is ordered, the host has already switched, and going back would leave the two sides apart. The
 * returned promise still rejects.
 */
async function requestSwitch(
  channel: ISecureChannel,
  request: ControlType,
  ack: ControlType,
  argument: number,
  timeoutMs: number,
  signal: AbortSignal | undefined,
  switchOver: () => void
): Promise<void> {
  const sequenceId = channel.nextSequenceId();
  await channel.request(createControlPacket(request, argument, sequenceId), {
    timeoutMs,
    signal,
    encrypt: true, // the host refuses these in plaintext
    predicate: (p) => p.header.sequenceId === sequenceId && tryDecodeControl(p)?.type === ack,
    onSent: switchOver,
  });
}

function requireSecureSession(channel: ISecureChannel, operation: string): void {
  if (!channel.isConnected) {
    throw new NalixStatus(StatusCode.UNAVAILABLE, `Session must be connected to ${operation}`);
  }
  const { secret, encryptionEnabled } = channel.sessionState;
  if (!secret || !encryptionEnabled) {
    throw new NalixStatus(StatusCode.FAILED_PRECONDITION, `An encrypted session is required to ${operation}`);
  }
}

/**
 * Rotates the session key with one HKDF ratchet step and restarts both sequence counters.
 * Matches RekeyExtensions.RekeyAsync in the C# SDK (ppn-systems/nalix#510).
 */
export async function rekey(channel: ISecureChannel, timeoutMs: number, signal?: AbortSignal): Promise<void> {
  requireSecureSession(channel, 'rekey');
  const state = channel.sessionState;
  await requestSwitch(channel, ControlType.SESSION_REKEY, ControlType.SESSION_REKEY_ACK, 0, timeoutMs, signal, () =>
    // Not derived earlier: the request may have waited for a recovery that installed another key.
    state.rotateKey(HandshakeX25519.deriveRekeySecret(state.secret!))
  );
}

/**
 * Switches the session to another authenticated cipher suite, keeping key and counters.
 * Matches CipherExtensions.UpdateCipherAsync in the C# SDK: the suite travels in the control frame's Reason field.
 */
export async function updateCipher(
  channel: ISecureChannel,
  suite: CipherSuiteType,
  timeoutMs: number,
  signal?: AbortSignal
): Promise<void> {
  requireSecureSession(channel, 'change the cipher');
  getAeadSuite(suite); // refuses a suite this SDK could not decrypt afterwards
  const { CIPHER_UPDATE, CIPHER_UPDATE_ACK } = ControlType;
  await requestSwitch(channel, CIPHER_UPDATE, CIPHER_UPDATE_ACK, suite, timeoutMs, signal, () => {
    channel.sessionState.algorithm = suite;
  });
}
