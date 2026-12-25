# Using generated code alone

The code [NxProto](nxproto.md) generates converts packets to bytes and back. It needs no client and no library besides the
standard one, so it also fits microcontrollers, message queues and files.

To talk to a Nalix host you need a session as well: handshake, encryption, framing. The [clients](../README.md#guides) do
that. There is none for microcontrollers.

The packets here are those of the [example contracts](../../examples/contracts).

## C

```c
#include "packets.h"

size_t write_reading(uint8_t *buffer, size_t size)
{
    SensorReading reading;
    sensor_reading_init(&reading); /* zeros, and the opcode */
    reading.device_id = 7;
    reading.temperature = 21.5f;
    return sensor_reading_encode(&reading, buffer, size); /* 0 when the buffer is too small */
}
```

`SensorReading` has a fixed size, so `uint8_t buffer[SENSOR_READING_MIN_SIZE]` is exactly enough.

When any packet can arrive, let `AnyPacket` find out which one it is:

```c
#include "packets.h"
#include <stdio.h>

void read_packet(const uint8_t *data, size_t size)
{
    AnyPacket any;
    if (!any_packet_decode(&any, data, size)) return; /* incomplete or malformed */

    switch (any.opcode) {
    case CHAT_MESSAGE_OPCODE: {
        const ChatMessage *chat = &any.value.chat_message;
        printf("%.*s\n", (int)chat->text.length, (const char *)chat->text.data);
        break;
    }
    default: /* another packet, or one that is not in the contracts */
        break;
    }
    any_packet_free(&any);
}
```

- **One kind of packet**: `chat_message_decode` reads a `ChatMessage` alone. It returns how many bytes it read, or 0 when
  they are incomplete or malformed, and leaves what follows to you. `packet_header_decode` reads just the header.
- **Room**: an `AnyPacket` is as large as the largest packet. On a small stack, read the header and then the packet itself.
- **Size**: `<packet>_size` tells how many bytes a packet needs.
- **Memory**: reading a packet with text or arrays allocates. Release it with `<packet>_free`, which exists only for such
  packets, or with `any_packet_free`. After a failure there is nothing to release.
- **Layout**: structs have the layout of the platform. Never cast a buffer to one.
- **Alignment and byte order**: the code reads and writes single bytes, so buffers may start at any address and the
  processor may have any byte order.
- **ESP-IDF**: add `src/packets.c` to `SRCS` and `include` to `INCLUDE_DIRS` of a component.

## Rust

```rust
use crate::packets::{AnyPacket, PacketError, SensorReading};

pub fn write_reading() -> Result<[u8; SensorReading::MIN_SIZE], PacketError> {
    let reading = SensorReading { device_id: 7, temperature: 21.5, ..Default::default() };
    let mut buffer = [0; SensorReading::MIN_SIZE];
    reading.encode(&mut buffer)?;
    Ok(buffer)
}

pub fn read_packet(data: &[u8]) -> Result<Option<String>, PacketError> {
    match AnyPacket::decode(data)? {
        Some(AnyPacket::ChatMessage(chat)) => Ok(Some(chat.text)),
        Some(_) => Ok(None), // another packet
        None => Ok(None),    // one that is not in the contracts
    }
}
```

`ChatMessage::decode` reads one kind of packet alone, `PacketHeader::decode` just the header.

The module works without `std`. Leave `packets_client.rs` out: only that one needs the client. So it is with the files
named `packets_client` in the other languages.

## TypeScript

```typescript
import { ChatMessage, decodePacket } from './packets.js';

export function writeChat(text: string): Uint8Array {
  return new ChatMessage({ text, sentAt: new Date() }).encode();
}

export function readPacket(data: Uint8Array): string | undefined {
  const packet = decodePacket(data); // undefined when it is not in the contracts
  return packet instanceof ChatMessage ? packet.text : undefined;
}
```

`decodePacket` returns an `AnyPacket`, which is any of the classes. It throws a `RangeError` when the data is incomplete or
malformed. `ChatMessage.decode` reads one kind of packet alone, `PacketHeader.decode` just the header.

## Python

```python
from datetime import datetime, timezone

from packets import ChatMessage, decode_packet


def write_chat(text: str) -> bytes:
    return ChatMessage(text=text, sent_at=datetime.now(timezone.utc)).encode()


def read_packet(data: bytes) -> str | None:
    packet = decode_packet(data)  # None when it is not in the contracts
    return packet.text if isinstance(packet, ChatMessage) else None
```

- **Requirements**: Python 3.10 and its standard library. The code passes `mypy --strict`.
- **Failures**: `decode` and `decode_packet` raise a `ValueError` when the data is incomplete or malformed, and `encode` when a
  member does not fit into its type.
- **Arguments**: packets and structures are dataclasses whose arguments have the order of the wire. Give them by name, as that
  order can change with the contracts. The header can only be given by name.
- **Header only**: `PacketHeader.decode` reads just the header.
- **Speed**: numbers next to each other in a contract are read and written in one step, as are lists of them. Declare them
  together where packets are large or many.
- **Tests**: `python -m unittest tests/test_packets.py`, or pytest.

## Packets that belong to no contract

`AnyPacket` knows the packets that were generated together and have an opcode. Those of Nalix itself, up to opcode `0x00FF`,
are not among them.
