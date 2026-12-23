# Protocol

What travels between a client and a Nalix 14.4 host. The clients take care of all of it; read this to debug, or to write a
client of your own. All numbers are little-endian.

## Frame

Every frame is a 6-byte header and a payload.

| Offset | Field | Type | Meaning |
| ---: | :--- | :--- | :--- |
| 0 | `OpCode` | `uint16` | Which packet this is. `0x0000` to `0x00FF` belong to Nalix. |
| 2 | `Flags` | `uint8` | See below |
| 3 | `Priority` | `uint8` | Delivery priority |
| 4 | `SequenceId` | `uint16` | Ties a reply to its request |

| Flag | Value | Meaning |
| :--- | ---: | :--- |
| `COMPRESSED` | `0x02` | The payload is an LZ4 block |
| `ENCRYPTED` | `0x04` | The payload is an encrypted envelope |
| `FRAGMENTED` | `0x08` | This is one part of a larger frame |
| `SYSTEM` | `0x80` | The packet belongs to Nalix |

How the fields of a packet fill the payload is described in the [type mapping](type-mapping.md).

## Transports

- **WebSocket**: one binary message carries one frame. The subprotocol is `nalix.v1`.
- **TCP**: a frame follows its total length as `uint16`, which counts its own two bytes. Larger frames are split into
  fragments.

## Compression

A frame is compressed before it is encrypted. Hosts drop a compressed frame that inflates to more than 256 KiB without an
answer, so the clients send larger payloads uncompressed.

## Session

| Step | Packets | |
| :--- | :--- | :--- |
| Handshake | `SESSION_INIT`, `SESSION_CHALLENGE`, `SESSION_PROOF`, `SESSION_ESTABLISHED` | X25519 with the key of the server. The client pins that key, or trusts it on first use. |
| Proof of work | `POW_REQUEST`, `POW_CHALLENGE`, `POW_PROOF` | Only when the host asks for it |
| Resume | `SESSION_SIGNAL` | Continues a session on a new connection, with a proof of the session key from both sides |
| Rekey | `SESSION_REKEY`, `SESSION_REKEY_ACK` | Replaces the key of a running session |

Hosts close a connection that does not authenticate within their handshake timeout.

## Encryption

An encrypted payload is an envelope:

```text
envelope header (12) | nonce (12, or 8 for Salsa20) | ciphertext | tag (16)
```

The cipher is ChaCha20-Poly1305 or Salsa20-Poly1305. The additional data is the envelope header, the nonce
and the 6-byte frame header with its final sequence id and the `ENCRYPTED` flag set.

Once a session has its key, every frame is encrypted except those of the handshake, the proof of work and the resume,
which come before the key is in place, and `SESSION_REKEY_ACK`.

### Replay protection

The envelope header carries a 32-bit sequence number. The first frame with a new key has number 1, that is after a full
handshake and after a rekey, and continues after a resume. A receiver accepts a number that is newer than the last one,
or an unseen one at most 31 behind it. After 2^32 - 1 frames the key has to be replaced.

### Rekey

The client switches to the new key right after it wrote `SESSION_REKEY`, and the host when it reads it. If the
acknowledgement is lost the new key stays, because the host has switched already.

## Closing

Hosts end WebSocket connections with a close code: `1000` for a normal end, `1001` when they shut down, `1009` when a
message was too large.

## Status codes

Both clients report failures with the same codes, which are those of gRPC:

| | | | |
| :--- | :--- | :--- | :--- |
| 0 `OK` | 5 `NOT_FOUND` | 10 `ABORTED` | 15 `DATA_LOSS` |
| 1 `CANCELLED` | 6 `ALREADY_EXISTS` | 11 `OUT_OF_RANGE` | 16 `UNAUTHENTICATED` |
| 2 `UNKNOWN` | 7 `PERMISSION_DENIED` | 12 `UNIMPLEMENTED` | |
| 3 `INVALID_ARGUMENT` | 8 `RESOURCE_EXHAUSTED` | 13 `INTERNAL` | |
| 4 `DEADLINE_EXCEEDED` | 9 `FAILED_PRECONDITION` | 14 `UNAVAILABLE` | |

When the host rejected a request, the error also has its reason, its advice and the time it asks to wait.

## Connection states

| State | Meaning |
| :--- | :--- |
| `IDLE` | Not connected yet |
| `CONNECTING` | Opening the connection |
| `READY` | The connection is open |
| `TRANSIENT_FAILURE` | Connecting failed or the connection was lost |
| `SHUTDOWN` | Disconnected on request |
