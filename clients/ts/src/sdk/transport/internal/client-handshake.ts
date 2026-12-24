import { x25519 } from '@noble/curves/ed25519.js';
import { Packet, PacketFlags, PacketPriority } from '../../../abstractions/networking/packets/index.js';
import { ControlType, ProtocolOpCode, ProtocolReason } from '../../../abstractions/networking/protocols/index.js';
import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';
import { createControlPacket, tryDecodeControl } from '../../../codec/protocol-frames/control.js';
import { decodePowChallenge, encodePowProof } from '../../../codec/protocol-frames/security/proof-of-work.js';
import { concatBytes, constantTimeEquals, isAllZero } from '../../../codec/security/bytes.js';
import { HandshakeX25519 } from '../../../codec/security/handshake-x25519.js';
import { solvePowChallenge } from '../../../codec/security/proof-of-work-solver.js';
import { HandshakeOptions, HandshakeResult, INegotiationChannel } from '../i-transport-session.js';
import { abortable } from './abort.js';

interface ServerChallenge {
  ephemeralKey: Uint8Array;
  nonce: Uint8Array;
  proof: Uint8Array;
}

/**
 * One run of the client side of the authenticated X25519 handshake.
 * Counterpart of Nalix.SDK.Transport.Internal.ClientHandshake (Nalix 14.4.5):
 *
 * 1. SESSION_INIT -> SESSION_CHALLENGE. When the host answers with SYSTEM_CONTROL ERROR / POW_REQUIRED, the client
 *    runs the proof-of-work exchange (POW_REQUEST -> POW_CHALLENGE, solve, POW_PROOF) and re-sends SESSION_INIT.
 * 2. Fetches the server static key (PUBLIC_KEY_REQUEST -> SESSION_TOFU) when none is pinned or trusted yet.
 * 3. Verifies the server proof and derives the keys.
 * 4. Installs the key, sends SESSION_PROOF and verifies SESSION_ESTABLISHED.
 *
 * Every handshake frame is sent in plaintext. The session state is untouched until step 4: a handshake that fails
 * earlier leaves the previous session resumable. One that fails in step 4 leaves no key installed.
 */
export class ClientHandshake {
  private readonly _clientKey = x25519.keygen();
  private readonly _clientNonce = crypto.getRandomValues(new Uint8Array(32));
  private readonly _timeoutMs: number;
  private readonly _deadline: number;
  private _masterSecret: Uint8Array = new Uint8Array(0);
  private _transcriptHash: Uint8Array = new Uint8Array(0);

  constructor(
    private readonly _channel: INegotiationChannel,
    private readonly _options: HandshakeOptions = {}
  ) {
    this._timeoutMs = _options.timeoutMs ?? _channel.config.connectTimeoutMs;
    this._deadline = performance.now() + (this._timeoutMs || Number.POSITIVE_INFINITY);
  }

  public async run(): Promise<HandshakeResult> {
    if (!this._channel.isConnected) {
      throw new NalixStatus(StatusCode.FAILED_PRECONDITION, 'Session must be connected to perform handshake');
    }
    const { config, sessionState } = this._channel;
    const pinned = this._options.serverPublicKey ?? config.serverPublicKey ?? sessionState.trustedServerKey;
    if (!pinned && !(this._options.allowTofu ?? config.allowTofu)) {
      throw new NalixStatus(StatusCode.PERMISSION_DENIED, 'ServerPublicKey is required when AllowTofu is disabled');
    }

    const challenge = await this.requestChallenge();
    const sharedSecretEE = this.agree(challenge.ephemeralKey, 'Ephemeral');
    const serverKey = pinned ?? (await this.fetchServerKey());
    const sessionKey = this.deriveKeys(challenge, sharedSecretEE, serverKey);
    const sessionToken = await this.establish(sessionKey);

    if (!pinned) {
      this.trust(serverKey);
    }
    return { sessionKey, sessionToken, serverPublicKey: serverKey, serverStaticKey: serverKey };
  }

  /** Wipes the key material of this run. The session key lives on in the session state. */
  public dispose(): void {
    this._clientKey.secretKey.fill(0);
    this._masterSecret.fill(0);
  }

  // ---- 1. Challenge ------------------------------------------------------------------------------------------------

  private async requestChallenge(): Promise<ServerChallenge> {
    let reply = await this.exchange(
      this.createInitPacket(),
      (p) => p.header.opcode === ProtocolOpCode.SESSION_CHALLENGE || isPowRequired(p)
    );
    if (isPowRequired(reply)) {
      await this.proveWork();
      reply = await this.exchange(this.createInitPacket(), (p) => p.header.opcode === ProtocolOpCode.SESSION_CHALLENGE);
    }

    const p = requirePayload(reply, 96, 'SessionChallenge');
    return { ephemeralKey: p.slice(0, 32), nonce: p.slice(32, 64), proof: p.slice(64, 96) };
  }

  private async proveWork(): Promise<void> {
    const reply = await this.exchange(
      createControlPacket(ControlType.POW_REQUEST),
      (p) => p.header.opcode === ProtocolOpCode.POW_CHALLENGE
    );
    const challenge = decodePowChallenge(reply.payload);
    const { signal } = this._options;
    const solution = await abortable(solvePowChallenge(challenge, this._deadline, undefined, signal), signal);

    // The proof is pipelined: no reply, SessionInit follows immediately.
    this._channel.send(systemPacket(ProtocolOpCode.POW_PROOF, encodePowProof(challenge, solution), PacketPriority.URGENT), {
      encrypt: false,
    });
  }

  private createInitPacket(): Packet {
    return systemPacket(
      ProtocolOpCode.SESSION_INIT,
      concatBytes(this._clientKey.publicKey, this._clientNonce),
      PacketPriority.URGENT
    );
  }

  // ---- 2. Server identity ------------------------------------------------------------------------------------------

  private async fetchServerKey(): Promise<Uint8Array> {
    const reply = await this.exchange(
      createControlPacket(ControlType.PUBLIC_KEY_REQUEST),
      (p) => p.header.opcode === ProtocolOpCode.SESSION_TOFU
    );
    return requirePayload(reply, 32, 'SessionTofu').slice(0, 32);
  }

  /** Pins a key that was trusted on first use, now that its owner has proven to hold it. */
  private trust(serverKey: Uint8Array): void {
    this._channel.sessionState.trustedServerKey = serverKey;
    try {
      this._channel.config.onServerKeyTrusted?.(serverKey);
    } catch {
      // Failing to store the key does not undo a successful handshake.
    }
  }

  // ---- 3. Keys -----------------------------------------------------------------------------------------------------

  private deriveKeys(challenge: ServerChallenge, sharedSecretEE: Uint8Array, serverKey: Uint8Array): Uint8Array {
    const sharedSecretSE = this.agree(serverKey, 'Static');
    this._masterSecret = HandshakeX25519.computeMasterSecret(sharedSecretEE, sharedSecretSE);
    sharedSecretEE.fill(0);
    sharedSecretSE.fill(0);

    this._transcriptHash = HandshakeX25519.computeTranscriptHash(
      this._clientKey.publicKey,
      this._clientNonce,
      challenge.ephemeralKey,
      challenge.nonce
    );
    const expected = HandshakeX25519.computeServerProof(this._masterSecret, this._transcriptHash);
    if (!constantTimeEquals(challenge.proof, expected)) {
      throw new NalixStatus(
        StatusCode.UNAUTHENTICATED,
        'SessionChallenge proof is invalid. Possible Man-in-the-Middle attack.'
      );
    }
    return HandshakeX25519.deriveSessionKey(this._masterSecret, this._clientNonce, challenge.nonce, this._transcriptHash);
  }

  private agree(publicKey: Uint8Array, which: string): Uint8Array {
    let shared: Uint8Array | null = null;
    try {
      shared = x25519.getSharedSecret(this._clientKey.secretKey, publicKey);
    } catch {
      // The library refuses low-order points itself; report them like the all-zero secret they produce.
    }
    if (!shared || isAllZero(shared)) {
      throw new NalixStatus(
        StatusCode.UNAUTHENTICATED,
        `Handshake key agreement failed: ${which} shared secret is all zero.`
      );
    }
    return shared;
  }

  // ---- 4. Commit ---------------------------------------------------------------------------------------------------

  private async establish(sessionKey: Uint8Array): Promise<bigint> {
    // The host switches when it reads SESSION_PROOF, so SESSION_ESTABLISHED already arrives under the new key.
    const state = this._channel.sessionState;
    state.installKey(sessionKey);
    try {
      const reply = await this.exchange(
        systemPacket(
          ProtocolOpCode.SESSION_PROOF,
          HandshakeX25519.computeClientProof(this._masterSecret, this._transcriptHash),
          PacketPriority.HIGH
        ),
        (p) => p.header.opcode === ProtocolOpCode.SESSION_ESTABLISHED
      );

      const p = requirePayload(reply, 40, 'SessionEstablished');
      const expected = HandshakeX25519.computeServerFinishProof(this._masterSecret, this._transcriptHash);
      if (!constantTimeEquals(p.slice(0, 32), expected)) {
        throw new NalixStatus(StatusCode.UNAUTHENTICATED, 'SessionEstablished proof is invalid');
      }

      const sessionToken = new DataView(p.buffer, p.byteOffset, p.byteLength).getBigUint64(32, true);
      state.activate(sessionToken);
      return sessionToken;
    } catch (err) {
      state.reset();
      throw err;
    }
  }

  // ---- Helpers -----------------------------------------------------------------------------------------------------

  private exchange(packet: Packet, predicate: (p: Packet) => boolean): Promise<Packet> {
    const timeoutMs = Math.floor(this._deadline - performance.now());
    if (timeoutMs <= 0) {
      throw new NalixStatus(StatusCode.DEADLINE_EXCEEDED, `Handshake did not complete within ${this._timeoutMs}ms`);
    }
    return this._channel.request(packet, { timeoutMs, signal: this._options.signal, encrypt: false, predicate });
  }
}

function systemPacket(opcode: ProtocolOpCode, payload: Uint8Array, priority: PacketPriority): Packet {
  return Packet.create(opcode, payload, { flags: PacketFlags.SYSTEM, priority });
}

function requirePayload(packet: Packet, size: number, name: string): Uint8Array {
  if (packet.payload.length < size) {
    throw new NalixStatus(StatusCode.INVALID_ARGUMENT, `Malformed ${name} payload: expected ${size} bytes`);
  }
  return packet.payload;
}

function isPowRequired(packet: Packet): boolean {
  const control = tryDecodeControl(packet);
  return control?.type === ControlType.ERROR && control.reason === ProtocolReason.POW_REQUIRED;
}
