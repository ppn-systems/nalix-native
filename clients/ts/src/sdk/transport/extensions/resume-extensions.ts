import { Packet, PacketFlags, PacketPriority } from '../../../abstractions/networking/packets/index.js';
import { ProtocolOpCode, ProtocolReason } from '../../../abstractions/networking/protocols/index.js';
import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';
import {
  SESSION_RESUME_PAYLOAD_SIZE,
  SessionResumeStage,
  decodeResumePayload,
  encodeResumePayload,
} from '../../../codec/protocol-frames/session/session-resume.js';
import { computeResumeProof, verifyResumeResponseProof } from '../../../codec/security/session-resume-proof.js';
import {
  ConnectWithResumeOptions,
  ConnectWithResumeResult,
  INegotiationChannel,
  ITransportSession,
  ResumeOptions,
} from '../i-transport-session.js';
import { throwIfAborted } from '../internal/abort.js';
import { SessionState } from '../session-state.js';

/** Whether the state holds what a resume needs. */
export function hasResumeState(state: SessionState): boolean {
  return state.canResume;
}

/**
 * Attempts to resume the session held in `sessionState` on a connected channel.
 * Matches ResumeExtensions.ResumeSessionAsync in the C# SDK.
 *
 * Returns NONE on success, otherwise why the resume did not happen. Throws UNAUTHENTICATED when the server's proof
 * does not verify, because then the peer does not hold the session key, and CANCELLED when `signal` is aborted.
 */
export async function resumeSession(channel: INegotiationChannel, options?: ResumeOptions): Promise<ProtocolReason> {
  if (!channel.isConnected) {
    throw new NalixStatus(StatusCode.FAILED_PRECONDITION, 'Session must be connected to perform resume.');
  }

  const state = channel.sessionState;
  if (!state.canResume) {
    return ProtocolReason.SESSION_NOT_FOUND;
  }
  const secret = state.secret!;

  let response: Packet;
  try {
    response = await channel.request(createResumeRequest(secret, state.sessionToken), {
      timeoutMs: options?.timeoutMs ?? channel.config.resumeTimeoutMs,
      signal: options?.signal,
      encrypt: false,
      predicate: (p) =>
        p.header.opcode === ProtocolOpCode.SESSION_SIGNAL &&
        p.payload.length >= SESSION_RESUME_PAYLOAD_SIZE &&
        p.payload[0] === SessionResumeStage.RESPONSE,
    });
  } catch (err) {
    throwIfAborted(options?.signal);
    const reason = resumeFailureReason(err);
    if (reason === null) {
      throw err;
    }
    return reason;
  }

  const message = decodeResumePayload(response.payload);
  if (message.reason !== ProtocolReason.NONE) {
    return message.reason;
  }
  if (!verifyResumeResponseProof(secret, message.sessionToken, message.proof)) {
    throw new NalixStatus(
      StatusCode.UNAUTHENTICATED,
      'Session resume response proof is invalid. Possible Man-in-the-Middle attack or clock skew.'
    );
  }

  state.activate(message.sessionToken);
  return ProtocolReason.NONE;
}

/**
 * Connects and attempts a session resume, falling back to a full handshake when allowed.
 * Matches ResumeExtensions.ConnectWithResumeDetailedAsync in the C# SDK: the host ends the connection after it
 * rejects a resume, so the fallback handshake always runs on a fresh transport, never on the rejected one.
 */
export async function connectWithResume(
  session: ITransportSession,
  options?: ConnectWithResumeOptions
): Promise<ConnectWithResumeResult> {
  const { signal } = options ?? {};
  if (!session.isConnected) {
    await session.connect({ signal });
  }

  let reason = ProtocolReason.NONE;
  if (!session.config.resumeEnabled) {
    reason = ProtocolReason.LOCAL_POLICY;
  } else if (!session.hasResumeState) {
    reason = ProtocolReason.SESSION_NOT_FOUND;
  } else {
    const fallback = session.config.resumeFallbackToHandshake;
    try {
      reason = await session.resumeSession(options);
    } catch (err) {
      if (!fallback || signal?.aborted) {
        throw err;
      }
      reason = ProtocolReason.NETWORK_ERROR;
    }

    if (reason === ProtocolReason.NONE) {
      return { resumed: true, reason };
    }
    if (reason === ProtocolReason.CANCELLED) {
      // disconnect() was called meanwhile: reopening the connection would undo it.
      throw new NalixStatus(StatusCode.CANCELLED, 'Session resume was cancelled', { reason });
    }
    if (!fallback) {
      throw new NalixStatus(StatusCode.UNAVAILABLE, `Session resume failed: ${ProtocolReason[reason] || reason}`, { reason });
    }
    await session.reconnectForResumeFallback({ signal });
  }

  await session.handshake({ signal });
  return { resumed: false, reason };
}

function createResumeRequest(secret: Uint8Array, sessionToken: bigint): Packet {
  const proof = computeResumeProof(secret, sessionToken);
  return Packet.create(
    ProtocolOpCode.SESSION_SIGNAL,
    encodeResumePayload(SessionResumeStage.REQUEST, sessionToken, ProtocolReason.NONE, proof),
    { flags: PacketFlags.SYSTEM, priority: PacketPriority.URGENT }
  );
}

/** Reasons a resume request may fail with that are an outcome, not an error; null for anything else. */
function resumeFailureReason(err: unknown): ProtocolReason | null {
  switch (err instanceof NalixStatus ? err.code : undefined) {
    case StatusCode.DEADLINE_EXCEEDED:
      return ProtocolReason.TIMEOUT;
    case StatusCode.CANCELLED:
      return ProtocolReason.CANCELLED;
    case StatusCode.UNAVAILABLE:
      return ProtocolReason.NETWORK_ERROR;
    default:
      return null;
  }
}
