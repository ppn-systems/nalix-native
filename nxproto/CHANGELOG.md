# Changelog

## 0.3.0 - Unreleased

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
