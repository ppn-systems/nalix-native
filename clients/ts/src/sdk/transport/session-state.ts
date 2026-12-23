import { CipherSuiteType } from '../../abstractions/security/cipher-suite-type.js';
import { SequenceCounter } from '../../environment/sequencing/sequence-counter.js';

/**
 * Encapsulates the runtime state of a transport session, separating ephemeral connection data
 * (like encryption keys and session tokens) from persistent configuration options.
 * Matches Nalix.SDK.Transport.SessionState.
 *
 * The envelope sequence counters live here, next to the key they belong to, so a SessionState
 * handed to a new session object for resume carries them along. Nalix 14.4.x restores its own
 * sequence state on resume (ppn-systems/nalix#479), so a resumed client must continue its
 * counters rather than start again at 0.
 */
export class SessionState {
  /**
   * The 32-byte encryption key used for secure communication.
   */
  public secret: Uint8Array | null = null;

  /**
   * The unique session token assigned by the server (64-bit uint).
   */
  public sessionToken: bigint = 0n;

  /**
   * Indicates whether AEAD encryption is actively applied to all outbound/inbound packets.
   */
  public encryptionEnabled: boolean = false;

  /**
   * Cipher suite negotiated for the current key: ChaCha20-Poly1305 after a handshake, or the suite of the last
   * updateCipher(). Null until one is negotiated, in which case ChannelConfig.algorithm applies.
   */
  public algorithm: CipherSuiteType | null = null;

  /**
   * Server static key trusted on first use. A key fetched over TOFU is pinned here once its handshake succeeds,
   * so later handshakes of this session refuse a server that presents another one.
   */
  public trustedServerKey: Uint8Array | null = null;

  /**
   * Envelope sequence numbers issued to outbound encrypted frames under the current key.
   */
  public readonly sendSequence: SequenceCounter = new SequenceCounter();

  /**
   * Envelope sequence numbers accepted from inbound encrypted frames under the current key,
   * with the replay window.
   */
  public receiveSequence: SequenceCounter = new SequenceCounter();

  /**
   * The key before the last rekey with its own replay window. Replies the server encrypted before it read the rekey
   * request are still on their way when the client switches. Used for receiving only, until the first frame under the
   * new key.
   */
  public previousKey: { readonly secret: Uint8Array; readonly receiveSequence: SequenceCounter } | null = null;

  /**
   * Restarts both sequence directions at 0. Called when a new key starts: a full handshake
   * and a rekey. Not called on reconnect or resume.
   */
  public resetSequenceCounters(): void {
    this.sendSequence.reset();
    this.receiveSequence.reset();
  }

  /** Whether the state holds what a session resume needs: a token and a 32-byte key. */
  public get canResume(): boolean {
    return this.sessionToken !== 0n && this.secret !== null && this.secret.length === 32;
  }

  /**
   * Installs a freshly negotiated key. A new key starts a new server-side session, so both sequence directions
   * restart at 0. Encryption stays off until activate(), because the frame that proves the key is plaintext.
   */
  public installKey(key: Uint8Array): void {
    this.resetSequenceCounters();
    this.previousKey = null;
    this.secret = key;
    this.algorithm = CipherSuiteType.Chacha20Poly1305;
    this.encryptionEnabled = false;
    this.sessionToken = 0n;
  }

  /** Commits the installed key: the server confirmed it and issued `sessionToken`. */
  public activate(sessionToken: bigint): void {
    this.sessionToken = sessionToken;
    this.encryptionEnabled = true;
  }

  /** Replaces the key of a live session (rekey). Token and cipher suite are kept; the counters restart. */
  public rotateKey(key: Uint8Array): void {
    this.previousKey = this.secret && { secret: this.secret, receiveSequence: this.receiveSequence };
    this.secret = key;
    this.receiveSequence = new SequenceCounter();
    this.sendSequence.reset();
  }

  /**
   * Resets the session state back to its unencrypted, initial state. The trusted server key is kept: forgetting it
   * would let the next handshake trust any server again.
   */
  public reset(): void {
    if (this.secret) {
      this.secret.fill(0);
      this.secret = null;
    }
    this.previousKey?.secret.fill(0);
    this.previousKey = null;
    this.sessionToken = 0n;
    this.encryptionEnabled = false;
    this.algorithm = null;
    this.resetSequenceCounters();
  }
}
