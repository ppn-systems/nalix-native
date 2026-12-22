# NxProto guide

How to declare packets in C# and generate code for other languages from them.

## Declaring packets

```csharp
[Packet]
[GenerateFormatter]
[SerializePackable(SerializeLayout.Explicit)]
public sealed partial class ChatMessage : PacketBase<ChatMessage>, IPacketStaticOpcode
{
    public static ushort StaticOpCode => 0x1003;

    [SerializeOrder(0)]
    public string Sender { get; set; } = "";

    [SerializeOrder(1)]
    public string Text { get; set; } = "";
}
```

- NxProto takes every class with `[Packet]`.
- The opcode comes from `[PacketOpcode]` on the class, or else from a static `StaticOpCode`, `OpCode`, `OpCodeValue` or
  `OPCODE`. Opcodes up to `0x00FF` belong to Nalix.
- Only members with `[SerializeOrder(n)]` or `[SerializeHeader(n)]` are included, in the order of `n`; those with
  `[SerializeIgnore]` are left out. Two members cannot share a number.
- The packet header comes first and need not be declared.
- Members can have the types in the [type mapping](../type-mapping.md).
- A packet that implements `IPacketStreamable` can be streamed by the clients, once its `IsEndOfStream` has a number too.

[`examples/contracts`](../../examples/contracts) is a complete project.

## Generating code

Take `nxproto` from the [releases](https://github.com/ppn-systems/nalix-native/releases), or run it from this repository:

```bash
dotnet restore examples/contracts/Chat.Contracts.csproj
```

```bash
dotnet run --project nxproto/src/NxProto -- examples/contracts/Chat.Contracts.csproj --c out/c --rust out/rust --ts out/ts
```

| Argument | |
| :--- | :--- |
| `<contracts>` | A restored `.csproj`, or a `.dll` with its dependencies next to it (`dotnet publish`) |
| `--c <directory>`, `--rust <directory>`, `--ts <directory>` | The languages to generate, at least one |
| `-v`, `--verbose` | Print details of failures |
| `-h`, `--help` and `--version` | |

It exits with 0 on success, 1 when generating failed and 2 when the arguments are wrong. Every problem in the contracts is
reported at once, and nothing is written then.

## What you get

| Language | Files |
| :--- | :--- |
| C | `include/packets.h`, `src/packets.c`, `tests/packets_test.c` |
| Rust | `src/packets.rs`, `src/packets_tests.rs` |
| TypeScript | `src/packets.ts`, `tests/packets.test.ts` |

The tests check that every packet survives a round trip. Generate again whenever the contracts change, and do not edit the
files.

A packet has the same parts everywhere, named in the style of the language:

| | C | Rust | TypeScript |
| :--- | :--- | :--- | :--- |
| Opcode | `CHAT_MESSAGE_OPCODE` | `ChatMessage::OPCODE` | `ChatMessage.OPCODE` |
| Smallest size | `CHAT_MESSAGE_MIN_SIZE` | `ChatMessage::MIN_SIZE` | `ChatMessage.MIN_SIZE` |
| Write | `chat_message_encode` | `encode` | `encode` |
| Read | `chat_message_decode` | `ChatMessage::decode` | `ChatMessage.decode` |
| A member `SentAt` | `sent_at` | `sent_at` | `sentAt` |

Next: use the packets with a client in [TypeScript](typescript.md), [Rust](rust.md) or [C](c.md), or
[on their own](generated-code.md).
