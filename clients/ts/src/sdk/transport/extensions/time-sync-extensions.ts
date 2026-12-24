import { ControlType } from '../../../abstractions/networking/protocols/index.js';
import { NalixStatus, StatusCode } from '../../../abstractions/nalix-status.js';
import {
  TIME_SYNC_PAYLOAD_SIZE,
  createTimeSyncPacket,
  isTimeSync,
  readTimeSyncTimestamp,
} from '../../../codec/protocol-frames/time-sync.js';
import { IPacketChannel, TimeSyncResult } from '../i-transport-session.js';

/**
 * Measures the network round trip with a SYSTEM_TIMESYNC PING / PONG.
 * Matches PingExtensions.PingAsync in the C# SDK.
 */
export async function ping(channel: IPacketChannel, timeoutMs: number, signal?: AbortSignal): Promise<number> {
  const sequenceId = channel.nextSequenceId();
  let start = performance.now();
  await channel.request(createTimeSyncPacket(ControlType.PING, Date.now(), start, sequenceId), {
    timeoutMs,
    signal,
    onSent: () => (start = performance.now()), // it may have waited for a reconnect
    predicate: (p) => p.header.sequenceId === sequenceId && isTimeSync(p, ControlType.PONG),
  });
  return performance.now() - start;
}

/**
 * Measures how far the server clock is ahead of the local one.
 * Matches TimeSyncExtensions.SyncTimeAsync in the C# SDK. A reply without a valid server time is rejected.
 */
export async function syncTime(
  channel: IPacketChannel,
  timeoutMs: number,
  signal?: AbortSignal
): Promise<TimeSyncResult> {
  const sequenceId = channel.nextSequenceId();
  let start = performance.now();
  let sentAt = Date.now();
  const reply = await channel.request(createTimeSyncPacket(ControlType.TIMESYNCREQUEST, sentAt, start, sequenceId), {
    timeoutMs,
    signal,
    onSent: () => {
      start = performance.now(); // it may have waited for a reconnect
      sentAt = Date.now();
    },
    predicate: (p) => p.header.sequenceId === sequenceId && isTimeSync(p, ControlType.TIMESYNCRESPONSE, 9),
  });

  const rttMs = performance.now() - start;
  const serverTime = readTimeSyncTimestamp(reply);
  if (serverTime <= 0) {
    throw new NalixStatus(
      StatusCode.DATA_LOSS,
      `Invalid server time ${serverTime} in the time sync reply (${TIME_SYNC_PAYLOAD_SIZE}-byte SYSTEM_TIMESYNC expected)`
    );
  }
  return { rttMs, offsetMs: serverTime - (sentAt + rttMs / 2) };
}
