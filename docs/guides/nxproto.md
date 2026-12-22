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

- NxProto takes every class with `[Packet]` that is not abstract or generic.
- The opcode comes from `[PacketOpcode]` on the class, or else from a static `StaticOpCode`, `OpCode`, `OpCodeValue` or
  `OPCODE`. Opcodes up to `0x00FF` belong to Nalix.
- As in Nalix, public members are included, and those with `[SerializeOrder(n)]` or `[SerializeHeader(n)]` whatever their
  visibility; `[SerializeIgnore]` leaves one out. They travel in the order of `n`, then those without a number in the order
  of declaration, base classes first. Two members cannot share a number.
- The packet header comes first and need not be declared.
- Members can have the types in the [type mapping](../type-mapping.md).
- A packet that implements `IPacketStreamable` can be streamed by the clients, once its `IsEndOfStream` has a number too.

- Names have to stay different in the generated code, where `UserId` and `User_Id` are both `user_id`, and a type cannot have
  the name of one the code brings along, such as `PacketHeader`. NxProto names what clashes.

[`examples/contracts`](../../examples/contracts) is a complete project.

## Generating code

Take `nxproto` from the [releases](https://github.com/ppn-systems/nalix-native/releases). It is a single native program that
starts at once; it asks the installed .NET SDK how the project is compiled. Or run it from this repository:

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

- It reads the source of a project, or the metadata of an assembly. Neither is built or executed.
- Members that other source generators add are only seen in an assembly.
- An assembly does not tell the order of fields and properties without `[SerializeOrder]` if a class has both. NxProto then
  asks for the project.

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
