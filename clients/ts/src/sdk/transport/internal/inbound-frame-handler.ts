import { Packet } from '../../../abstractions/networking/packets/index.js';
import { ControlType, ProtocolOpCode, ProtocolReason } from '../../../abstractions/networking/protocols/index.js';
import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';
import { decodeDirective, directiveToStatus } from '../../../codec/protocol-frames/directive.js';
import { FramePipeline } from '../../../codec/transforms/frame-pipeline.js';
import { SequenceCounter, STREAM_REPLAY_WINDOW } from '../../../environment/sequencing/sequence-counter.js';
import { SessionState } from '../session-state.js';
import { PacketRoutes } from './packet-routes.js';
import { PendingRequestManager } from './pending-request-table.js';
import { SubscriptionManager } from './session-event-dispatcher.js';

/**
 * Turns one inbound transport message into a decoded, replay-checked packet and routes it to the pending request it
 * answers or to the subscribers. Counterpart of WsFrameReader plus the pending request lookup in the C# SDK.
 */
export class InboundFrameHandler {
  constructor(
    private readonly _maxMessageSize: number,
    private readonly _state: SessionState,
    private readonly _pending: PendingRequestManager,
    private readonly _routes: PacketRoutes,
    private readonly _events: SubscriptionManager
  ) {}

  /** Decodes one message. Returns null when the frame was dropped; the reason went to the error listeners. */
  public decode(buffer: Uint8Array): Packet | null {
    let raw: Packet | undefined;
    let packet: Packet;
    let seq: number | undefined;
    let counter: SequenceCounter;
    try {
      raw = Packet.decode(buffer); // first, so that the request it answers fails with the reason
      if (buffer.length > this._maxMessageSize) {
        throw new NalixStatus(
          StatusCode.RESOURCE_EXHAUSTED,
          `Inbound frame of ${buffer.length} bytes exceeds maxMessageSize ${this._maxMessageSize}`
        );
      }
      ({ packet, seq, counter } = this.open(raw));
    } catch (err: unknown) {
      this.reportFailure(err, raw);
      return null;
    }
    return this.acceptSequence(packet, seq, counter) ? packet : null;
  }

  /** Decrypts and decompresses, under the key before the last rekey if the frame is a late one. */
  private open(raw: Packet): { packet: Packet; seq: number | undefined; counter: SequenceCounter } {
    const previous = this._state.previousKey;
    try {
      const opened = FramePipeline.processInboundWithSeq(raw, this._state);
      if (opened.seq !== undefined) {
        this._state.previousKey = null; // the server uses the new key now
      }
      return { ...opened, counter: this._state.receiveSequence };
    } catch (err: unknown) {
      if (!previous) {
        throw err;
      }
      try {
        const late = { secret: previous.secret, encryptionEnabled: true };
        return { ...FramePipeline.processInboundWithSeq(raw, late), counter: previous.receiveSequence };
      } catch {
        throw err;
      }
    }
  }

  /** Routes a decoded packet: verdict on a request, reply to a request, part of a stream, or push to subscribers. */
  public dispatch(packet: Packet): void {
    if (this.tryRejectByDirective(packet) || this._pending.tryResolve(packet) || this._routes.deliver(packet)) {
      return;
    }
    this._events.dispatchPacket(packet);
  }

  /**
   * Surfaces an inbound frame that could not be decoded. If its header was parsed, the matching pending request is
   * rejected, so the caller gets the real failure instead of DEADLINE_EXCEEDED.
   */
  private reportFailure(err: unknown, packet: Packet | undefined): void {
    const status =
      err instanceof NalixStatus
        ? err
        : new NalixStatus(StatusCode.DATA_LOSS, `Inbound frame rejected: ${(err as Error)?.message ?? String(err)}`);
    if (packet) {
      void (this._pending.cancel(packet.header.sequenceId, status) || this._routes.fail(packet.header.sequenceId, status));
    }
    this._events.dispatchError(status);
  }

  /**
   * Replay protection, as the C# SDK's frame readers and the host do: an encrypted frame must carry a sequence
   * number newer than the last accepted one, or an unseen one inside the 32-slot window.
   */
  private acceptSequence(packet: Packet, seq: number | undefined, counter: SequenceCounter): boolean {
    if (!counter.isValid(seq, STREAM_REPLAY_WINDOW)) {
      // Dropped without touching pending requests: a replayed frame must not be able to fail a live request.
      this._events.dispatchError(
        new NalixStatus(
          StatusCode.ALREADY_EXISTS,
          `Replayed or stale frame dropped (opcode 0x${packet.header.opcode.toString(16)}, seq ${seq}, last accepted ${counter.current})`,
          { reason: ProtocolReason.REPLAY_DETECTED }
        )
      );
      return false;
    }
    if (seq !== undefined) {
      counter.updateTo(seq);
    }
    return true;
  }

  /**
   * A FAIL directive answers a request the host refused (for example RATE_LIMITED when its pending budget is full,
   * ppn-systems/nalix#520). It echoes the request's sequence ID and names the denied opcode in Arg0 (0 = not
   * stated): fail that request now instead of letting it run into its timeout.
   */
  private tryRejectByDirective(packet: Packet): boolean {
    if (packet.header.opcode !== ProtocolOpCode.SYSTEM_DIRECTIVE) {
      return false;
    }
    try {
      const directive = decodeDirective(packet);
      if (directive.type !== ControlType.FAIL || directive.sequenceId === 0) {
        return false;
      }
      const status = directiveToStatus(directive);
      return (
        this._pending.rejectFor(directive.sequenceId, directive.arg0, status) ||
        this._routes.fail(directive.sequenceId, status, directive.arg0)
      );
    } catch {
      return false; // malformed directive: let subscribers see the raw frame
    }
  }
}
