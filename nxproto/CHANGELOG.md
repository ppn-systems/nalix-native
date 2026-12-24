# Changelog

## 0.4.0 - Unreleased

### Breaking

- **Generated code** refuses data that goes on after a packet, as Nalix does. `decode` in Rust and TypeScript and `*_read` and
  `*_next` in C fail, where they left out what a newer host had added. `*_decode` in C still returns how much it read.
- Two packets with the same opcode are an error, as they are for the compiler of Nalix.
- A packet or type cannot be named `AnyPacket`, nor `Object`, `decodePacket`, `encoder` or `decoder` in TypeScript.
- Interfaces with `[RpcService]` were ignored and are now generated. One that no client could call, such as with a parameter
  that is not a packet, is an error.
- C members with a name that GNU C, `errno.h` or C++ takes end in an underscore: `linux_`, `unix_`, `errno_`, `thread_local_`,
  `static_assert_`, `bitand_`, `wchar_t_` and the like.

### Added

- **Services**: an interface with `[RpcService]` becomes a class with a method for every call, such as `ChatClient.login`, which
  knows the packets it sends and gets back. In Rust and C it is in the `packets_client` file they had already; TypeScript and
  Python get one when there is a service, the latter for both of its sessions.
- **Python**: `--python` writes dataclasses with type hints for Python 3.10 and later, which need only the standard library.
- `AnyPacket` reads whichever packet arrives: `AnyPacket::decode` in Rust, `decodePacket` in TypeScript, `decode_packet` in
  Python, `any_packet_decode` and `any_packet_free` in C.
- Several projects or assemblies can be given, whose packets go into the same files.
- A note names the projects whose packets are left out because only another project refers to them.
- `--check` writes nothing and exits with 1 when files differ from the contracts.
- Rust clients learn from `packets_client.rs` which packets have an `IsTerminator`, and collect a stream without its
  terminator. This needs `nalix-native` 0.4.0.

### Faster

- **TypeScript**: packets with short text take about half the time to write, and lists a third less to read.
- **C**: built with GCC, packets of numbers take about half the time with `-Os`, without larger code, and 20 to 50 percent less
  with `-O2`. Clang gains little; with `-O2` it writes 1000 numbers of a list in 0.4 instead of 0.1 µs.

### Fixed

- The opcode of a packet that implements `IPacketStaticOpcode` explicitly or in a base class was 0, which stands for any
  packet.
- Files that stay the same are not written again, so that nothing is built again because of them.

## 0.3.0 - 2026-12-22

### Breaking

- **Command line**: the contracts are the first argument and the options are shorter.

  | Before | Now |
  | :--- | :--- |
  | `--project X.csproj`, `--assembly X.dll` | `X.csproj`, `X.dll` |
  | `--c-out`, `--rust-out`, `--ts-out` | `--c`, `--rust`, `--ts` |

- **Generated code** has the same names in every language.

  | | Before | Now |
  | :--- | :--- | :--- |
  | C functions | `chatmessage_serialize`, `chatmessage_deserialize` | `chat_message_encode`, `chat_message_decode` |
  | C macros | `PACKET_CHATMESSAGE_OPCODE`, `CHATMESSAGE_SIZE` | `CHAT_MESSAGE_OPCODE`, `CHAT_MESSAGE_MIN_SIZE` |
  | C members | `SentAt`, `Header.OpCode` | `sent_at`, `header.opcode` |
  | C types | `NalixString`, `StringArray`, `int128_t` | `Text`, `TextArray`, `Int128` |
  | C, `byte[]` | `NalixString` | `ByteArray` |
  | C test | `packet_test.c` | `packets_test.c` |
  | Rust | `serialize`, `deserialize`, `op_code`, `FIXED_SIZE` | `encode`, `decode`, `opcode`, `MIN_SIZE` |
  | Rust, `string` | `Vec<u8>` | `String` |
  | C, `T?` | `has_name` and `name` | `name.has_value` and `name.value` |
  | TypeScript | `FIXED_SIZE`, `NALIX_HEADER_SIZE` | `MIN_SIZE`, `PacketHeader.SIZE` |

- **Values** have types that say what they are. The bytes on the wire are the same.

  | C# | C | Rust | TypeScript |
  | :--- | :--- | :--- | :--- |
  | `DateTime` | `DateTime`, an `int64_t` | `DateTime`, was `i64` | `Date`, was `bigint` |
  | `DateTimeOffset` | `DateTimeOffset` | `DateTimeOffset`, was `[u8; 16]` | `Date`, was `Uint8Array` |
  | `Guid` | `Guid` | `Guid`, was `[u8; 16]` | `string`, was `Uint8Array` |
  | an enum | constants | a type, was a number | a type, was a number |

- A new packet in Rust has its opcode, as in C and TypeScript.
- The tool is one project, `NxProto`, in place of `NXProto.Core`, `NXProto.Engine` and `NXProto.Cli`.
- Public members without `[SerializeOrder]` are included, because Nalix writes them too.
- An opcode that is only known when the program runs is an error, and so are contracts without any packet.

### Added

- Constructors in TypeScript take the members: `new LoginRequest({ user: 'ana' })`.
- `packets_client.rs`, and `packets_client.h` with `packets_client.c`, send and receive the packets through the native client.
- The `<summary>` comments of the contracts, in the generated code.
- C: `*_size`, `text_of`, `guid_parse`, `guid_format`, `date_time_from_unix_ms` and `date_time_to_unix_ms`.
- The other types Nalix can write: dictionaries, nested collections, nullable values everywhere, classes and structs with
  `[GenerateFormatter]`, plain structs, tuples, `Queue<T>`, `Stack<T>`, `ReadOnlyMemory<T>`, `Snowflake` and `BufferLease`.
- Members of base classes, private members with `[SerializeOrder]`, and fields wrapped by a property.

### Changed

- The released program is native code: one file of about 20 MB that needs no unpacking and starts at once. New are Linux and macOS on ARM64.
- Contracts are read by the C# compiler alone. Assemblies are no longer loaded, and MSBuild is asked through the SDK.
- `packets.h` declares only the types its packets use.
- Errors go to the error output, and wrong arguments exit with 2.

### Fixed

- A project that was built already is read completely.
- Names that a language reserves or that clash in the generated code no longer produce code that does not compile.
- Every supported type is read and written as Nalix does, which tests now check against Nalix itself.
- The released binaries read `.csproj` files again. They missed a part of the compiler.
- A project whose packages are missing gives an error that says so.
- Generated Rust does not fail the formatting check of the project it is in.
