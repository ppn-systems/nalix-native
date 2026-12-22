# Type mapping

How the members of a packet travel, and what NxProto makes of them. The conformance tests check every row against Nalix
itself. Numbers are little-endian.

A packet is its [header](protocol.md#frame), then its members in the order of `[SerializeOrder]`, without padding.

## Single values

| C# | Bytes | On the wire | C | Rust | TypeScript |
| :--- | ---: | :--- | :--- | :--- | :--- |
| `bool` | 1 | 0 or 1; anything else reads as true | `uint8_t` | `bool` | `boolean` |
| `byte`, `sbyte` | 1 | Integer | `uint8_t`, `int8_t` | `u8`, `i8` | `number` |
| `ushort`, `short` | 2 | Integer | `uint16_t`, `int16_t` | `u16`, `i16` | `number` |
| `uint`, `int` | 4 | Integer | `uint32_t`, `int32_t` | `u32`, `i32` | `number` |
| `ulong`, `long` | 8 | Integer | `uint64_t`, `int64_t` | `u64`, `i64` | `bigint` |
| `UInt128`, `Int128` | 16 | Integer | `UInt128`, `Int128` | `u128`, `i128` | `Uint8Array` |
| `char` | 2 | UTF-16 code unit | `uint16_t` | `u16` | `number` |
| `Half` | 2 | The bits of the number | `uint16_t` | `u16` | `number` |
| `float` | 4 | IEEE 754 | `float` | `f32` | `number` |
| `double` | 8 | IEEE 754 | `double` | `f64` | `number` |
| `decimal` | 16 | `int32` low, middle, high, flags | `Decimal` | `[u8; 16]` | `Uint8Array` |
| `DateTime`, `TimeSpan`, `TimeOnly` | 8 | Ticks of 100 ns | `int64_t` | `i64` | `bigint` |
| `DateOnly` | 4 | Days since 0001-01-01 | `int32_t` | `i32` | `number` |
| `DateTimeOffset` | 16 | UTC ticks (8), offset in minutes (2), zeros (6) | `DateTimeOffset` | `[u8; 16]` | `Uint8Array` |
| `Guid` | 16 | As .NET holds it: the first three groups are little-endian | `Guid` | `[u8; 16]` | `Uint8Array` |
| `Bytes16`, `Bytes32`, `Bytes64` | 16, 32, 64 | The bytes | the same names | `[u8; N]` | `Uint8Array` |
| an enum | | Its underlying type | | | |

## Values of variable size

| C# | On the wire | C | Rust | TypeScript |
| :--- | :--- | :--- | :--- | :--- |
| `string` | Length in bytes, UTF-8 | `Text` | `String` | `string` |
| `byte[]`, `Memory<byte>`, `ReadOnlyMemory<byte>` and other collections of `byte` | Length, bytes | `ByteArray` | `Vec<u8>` | `Uint8Array` |
| A collection of any type above | Count, elements | `Int32Array`, `TextArray`, ... | `Vec<T>` | `T[]` |
| `T?` of a value type | 0, or 1 and the value | `has_name` and `name` | `Option<T>` | `T \| null` |

Collections are `T[]`, `List<T>`, `IReadOnlyList<T>`, `HashSet<T>`, `Queue<T>`, `Stack<T>`, `ImmutableArray<T>`,
`Memory<T>` and `ReadOnlyMemory<T>`. In C, a collection of `bool` is a `ByteArray`.

- Lengths and counts are `int32`. -1 stands for null and 0 for empty; both are followed by nothing.
- C keeps null apart from empty. Rust and TypeScript read null as empty and write empty.
- Refused as malformed: a length below -1 or beyond the end of the data, and a nullable marker other than 0 or 1.

## Not supported

NxProto stops and names every member of a type that is not listed above. Guessing a layout would produce packets the host
misreads.

| Type | Use instead |
| :--- | :--- |
| Other classes and structs, interfaces, `object` | Their members, in the packet |
| Collections of collections, arrays with several dimensions | One flat array and its dimensions |
| Collections of nullable values, such as `int?[]` | Two arrays, or a reserved value |
| `Dictionary<TKey, TValue>`, tuples | One array of keys and one of values |
