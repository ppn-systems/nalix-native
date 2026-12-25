# NxProto guide

How to declare packets in C# and generate code for other languages from them.

## Declaring packets

```csharp
/// <summary>A message, sent by a client and then pushed to every other one.</summary>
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
- The opcode is the `StaticOpCode` that implements `IPacketStaticOpcode`, or else a static `StaticOpCode`, `OpCode`,
  `OpCodeValue` or `OPCODE`. It has to be a constant that no other packet has. Opcodes up to `0x00FF` belong to Nalix.
- As in Nalix, public members are included, and those with `[SerializeOrder(n)]` or `[SerializeHeader(n)]` whatever their
  visibility; `[SerializeIgnore]` leaves one out. They travel in the order of `n`, then those without a number in the order
  of declaration, base classes first. Two members cannot share a number.
- The packet header comes first and need not be declared.
- Members can have the types in the [type mapping](../type-mapping.md).
- The `<summary>` of a packet, a member, an enum or one of its values becomes a comment in the generated code. An assembly
  has them in the `.xml` file next to it, which the compiler writes with `<GenerateDocumentationFile>`.
- A packet that implements `IPacketStreamable` can be streamed by the clients, once its `IsEndOfStream` has a number too.
  With `IPacketStreamTerminator` and a member `bool IsTerminator` of its own, its last one can say that it holds no data:
  calls that collect a stream leave that one out, as in C#. An `IsTerminator` that is computed from other members does not
  travel, so the clients know nothing of it.
- Interfaces with `[RpcService]` become [clients](#services).
- Names have to stay different in the generated code, where `UserId` and `User_Id` are both `user_id`, and a type cannot have
  the name of one the code brings along, such as `PacketHeader` or `AnyPacket`. NxProto names what clashes.
- Nalix writes no text or collection above 1,048,576 bytes or items, unless its options say so. Generated code does not
  check that.

[`examples/contracts`](../../examples/contracts) is a complete project.

### Services

An interface with `[RpcService]` says which packet answers which. The C# client, in the package `Nalix.SDK`, takes the same
one in `session.CreateRpcClient<IChat>()`:

```csharp
/// <summary>What a client can ask of the chat.</summary>
[RpcService]
public interface IChat
{
    /// <summary>Signs a user in.</summary>
    ValueTask<LoginReply> LoginAsync(LoginRequest request, CancellationToken cancellationToken = default);

    /// <summary>Returns older messages, the newest first.</summary>
    RpcStream<HistoryItem> HistoryAsync(HistoryQuery query, CancellationToken cancellationToken = default);

    /// <summary>Shows a message to everyone.</summary>
    ValueTask PostAsync(ChatMessage message, CancellationToken cancellationToken = default);
}
```

The other languages get a `ChatClient` with a method for each. It only forwards to the session it is given, and takes the same
options, so a wrong pair of packets no longer compiles:

| | |
| :--- | :--- |
| TypeScript | `const reply = await new ChatClient(session).login(new LoginRequest({ user, password }))` |
| Rust | `let reply = ChatClient(&session).login(&request)?;`, and `login_with(&request, &options)` |
| Python | `reply = ChatClient(session).login(LoginRequest(user, password), timeout=5.0)` |
| Python, asyncio | `reply = await AsyncChatClient(session).login(LoginRequest(user, password))` |
| C | `chat_client_login(session, &request, 0, &reply)`, then `login_reply_free` if the reply has one |

| In C# | |
| :--- | :--- |
| `Task<T>`, `ValueTask<T>` or `RpcCall<T>` | Sends the packet and waits for a `T` |
| `RpcStream<T>` | Sends the packet and reads every `T` up to the last one. `T` needs a serialized `bool IsEndOfStream` |
| `Task` or `ValueTask` | Sends the packet and waits for nothing |

- The first parameter is the packet to send. After it can come what the C# client knows: `RequestOptions`,
  `CancellationToken`, `bool? encrypt` and `Func<T, bool>`. Those do not travel. Anything else is an error: make it a member
  of the packet.
- Packets have to be among the contracts, and an answer needs an opcode.
- `IChat` becomes `ChatClient`, and `LoginAsync` becomes `login`. Methods of base interfaces are included.
- The host does not implement the interface. It still has a handler for each packet.
- Neither the interface nor its methods can be generic, and there are no overloads. An interface without methods is left out.

## Generating code

Take `nxproto` from the [releases](https://github.com/ppn-systems/nalix-native/releases). It is a single native program that
starts at once; it asks the installed .NET SDK how the project is compiled. Or run it from this repository:

```bash
dotnet restore examples/contracts/Chat.Contracts.csproj
```

```bash
dotnet run --project nxproto/src/NxProto -- examples/contracts/Chat.Contracts.csproj --c out/c --rust out/rust --ts out/ts --python out/python
```

| Argument | |
| :--- | :--- |
| `<contracts>...` | Restored `.csproj` files, or `.dll` files with their dependencies next to them (`dotnet publish`) |
| `--c <directory>`, `--rust <directory>`, `--ts <directory>`, `--python <directory>` | The languages to generate, at least one |
| `--check` | Write nothing, and fail when files differ from the contracts |
| `-v`, `--verbose` | Print details of failures |
| `-h`, `--help` and `--version` | |

- It reads the source of a project, or the metadata of an assembly. Neither is built or executed.
- Only packets of the contracts it is given are generated, not those of projects they refer to: a note names these. Give
  them as well to get all packets in the same files, with types they share only once. Give either projects or assemblies
  then: a comment that only one of them has makes two types out of one.
- Files that stay the same are not touched.
- Members that other source generators add are only seen in an assembly.
- An assembly does not tell the order of fields and properties without `[SerializeOrder]` if a class has both. NxProto then
  asks for the project.

It exits with 0 on success, 1 when generating failed or `--check` found a difference, and 2 when the arguments are wrong.
Every problem in the contracts is reported at once, and nothing is written then.

### In a build

Let the CI fail when someone forgot to generate again:

```bash
nxproto Chat.Contracts.csproj --ts web --check
```

`--check` names the files and the command that updates them. How lines end makes no difference.

To generate after every build of the contracts, add this to their project. Because files that stay the same keep their old
date, a file of its own remembers when the target ran; do the same in a Makefile.

```xml
<Target Name="GeneratePackets" AfterTargets="Build"
        Inputs="@(Compile);$(MSBuildProjectFullPath)" Outputs="$(IntermediateOutputPath)nxproto.stamp">
  <Exec Command="nxproto &quot;$(MSBuildProjectFullPath)&quot; --ts ../web" />
  <Touch Files="$(IntermediateOutputPath)nxproto.stamp" AlwaysCreate="true" />
</Target>
```

With npm, a script `"prebuild": "nxproto ../contracts/Chat.Contracts.csproj --ts ."` runs before `build`.

## What you get

| Language | Files |
| :--- | :--- |
| C | `include/packets.h`, `src/packets.c`, `include/packets_client.h`, `src/packets_client.c`, `tests/packets_test.c` |
| Rust | `src/packets.rs`, `src/packets_client.rs`, `src/packets_tests.rs` |
| TypeScript | `src/packets.ts`, `tests/packets.test.ts`; `src/packets_client.ts` when there is a service |
| Python | `src/packets.py`, `tests/test_packets.py`; `src/packets_client.py` when there is a service |

The files named `packets_client` need the [client](../README.md#guides) of the language: they hold the [services](#services),
and in C and Rust what connects the packets to a session. Leave them out if you do not use it. No other file knows of them.
The tests check that every packet survives a round trip.

Generate again whenever the contracts change, and do not edit the files. NxProto deletes none: when the last service is gone,
remove its file in TypeScript and Python yourself.

In Python, `packets_client.py` finds `packets.py` next to it, whether both are in a package or `src` is a folder where Python
looks for modules. In a package, `mypy` does not check what the calls take and return; Pyright does.

A packet has the same parts everywhere, named in the style of the language:

| | C | Rust | TypeScript | Python |
| :--- | :--- | :--- | :--- | :--- |
| New | `chat_message_init` | `ChatMessage { text, ..Default::default() }` | `new ChatMessage({ text })` | `ChatMessage(text=text)` |
| Opcode | `CHAT_MESSAGE_OPCODE` | `ChatMessage::OPCODE` | `ChatMessage.OPCODE` | `ChatMessage.OPCODE` |
| Smallest size | `CHAT_MESSAGE_MIN_SIZE` | `ChatMessage::MIN_SIZE` | `ChatMessage.MIN_SIZE` | `ChatMessage.MIN_SIZE` |
| Write | `chat_message_encode` | `encode` | `encode` | `encode` |
| Read | `chat_message_decode` | `ChatMessage::decode` | `ChatMessage.decode` | `ChatMessage.decode` |
| Read any packet | `any_packet_decode` | `AnyPacket::decode` | `decodePacket` | `decode_packet` |
| A member `SentAt` | `sent_at` | `sent_at` | `sentAt` | `sent_at` |
| A value `LoginStatus.WrongPassword` | `LOGIN_STATUS_WRONG_PASSWORD` | `LoginStatus::WRONG_PASSWORD` | `LoginStatus.WrongPassword` | `LoginStatus.WRONG_PASSWORD` |

Reading refuses data that goes on after the packet, as Nalix does. A member added on the host therefore makes older clients
refuse the packet: generate and release them together. Only `<packet>_decode` in C leaves this to you, as it returns how much
it read.

Next: use the packets with a client in [TypeScript](typescript.md), [Rust](rust.md), [Python](python.md) or [C](c.md),
or [on their own](generated-code.md).
