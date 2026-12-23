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

Read the header first to find out which packet arrived:

```c
#include "packets.h"
#include <stdio.h>

void read_packet(const uint8_t *data, size_t size)
{
    PacketHeader header;
    if (packet_header_decode(&header, data, size) == 0) return;

    if (header.opcode == CHAT_MESSAGE_OPCODE) {
        ChatMessage chat;
        if (chat_message_decode(&chat, data, size) == 0) return; /* incomplete or malformed */
        printf("%.*s\n", (int)chat.text.length, (const char *)chat.text.data);
        chat_message_free(&chat);
    }
}
```

- **Size**: `<packet>_size` tells how many bytes a packet needs.
- **Memory**: reading a packet with text or arrays allocates. Release it with `<packet>_free`, which exists only for such
  packets. After a failure there is nothing to release.
- **Layout**: structs have the layout of the platform. Never cast a buffer to one.
- **Alignment and byte order**: the code reads and writes single bytes, so buffers may start at any address and the
  processor may have any byte order.
- **ESP-IDF**: add `src/packets.c` to `SRCS` and `include` to `INCLUDE_DIRS` of a component.

## Rust

```rust
use crate::packets::{ChatMessage, PacketError, PacketHeader, SensorReading};

pub fn write_reading() -> Result<[u8; SensorReading::MIN_SIZE], PacketError> {
    let reading = SensorReading { device_id: 7, temperature: 21.5, ..Default::default() };
    let mut buffer = [0; SensorReading::MIN_SIZE];
    reading.encode(&mut buffer)?;
    Ok(buffer)
}

pub fn read_packet(data: &[u8]) -> Result<Option<String>, PacketError> {
    match PacketHeader::decode(data)?.opcode {
        ChatMessage::OPCODE => Ok(Some(ChatMessage::decode(data)?.text)),
        _ => Ok(None),
    }
}
```

The module works without `std`. Leave `packets_client.rs` out: only that one needs the client. `packets_client.c` and
`packets_client.h` are the same for C.

## TypeScript

```typescript
import { ChatMessage, PacketHeader } from './packets.js';

export function writeChat(text: string): Uint8Array {
  return new ChatMessage({ text, sentAt: new Date() }).encode();
}

export function readPacket(data: Uint8Array): string | undefined {
  return PacketHeader.decode(data).opcode === ChatMessage.OPCODE ? ChatMessage.decode(data).text : undefined;
}
```
