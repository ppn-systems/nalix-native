# Type mapping

How the members of a packet travel, and what NxProto makes of them. The conformance tests check every row against Nalix
itself. Numbers are little-endian.

A packet is its [header](protocol.md#frame), then its members without padding. Which members, and in which order, is up to
the attributes that the [guide](guides/nxproto.md#declaring-packets) explains.

## Single values

| C# | Bytes | On the wire | C | Rust | TypeScript | Python |
| :--- | ---: | :--- | :--- | :--- | :--- | :--- |
| `bool` | 1 | 0 or 1; anything else reads as true | `uint8_t` | `bool` | `boolean` | `bool` |
| `byte`, `sbyte` | 1 | Integer | `uint8_t`, `int8_t` | `u8`, `i8` | `number` | `int` |
| `ushort`, `short` | 2 | Integer | `uint16_t`, `int16_t` | `u16`, `i16` | `number` | `int` |
| `uint`, `int` | 4 | Integer | `uint32_t`, `int32_t` | `u32`, `i32` | `number` | `int` |
| `ulong`, `long` | 8 | Integer | `uint64_t`, `int64_t` | `u64`, `i64` | `bigint` | `int` |
| `UInt128`, `Int128` | 16 | Integer | `UInt128`, `Int128` | `u128`, `i128` | `Uint8Array` | `int` |
| `char` | 2 | UTF-16 code unit | `uint16_t` | `u16` | `number` | `int` |
| `Half` | 2 | The bits of the number | `uint16_t` | `u16` | `number` | `int` |
| `float` | 4 | IEEE 754 | `float` | `f32` | `number` | `float` |
| `double` | 8 | IEEE 754 | `double` | `f64` | `number` | `float` |
| `decimal` | 16 | `int32` low, middle, high, flags | `Decimal` | `[u8; 16]` | `Uint8Array` | `Decimal` |
| `DateTime` | 8 | Ticks of 100 ns since 0001-01-01 in the lower 62 bits, `Kind` in the upper two | `DateTime` | `DateTime` | `Date` | `datetime` |
| `TimeSpan`, `TimeOnly` | 8 | Ticks of 100 ns | `int64_t` | `i64` | `bigint` | `int` |
| `DateOnly` | 4 | Days since 0001-01-01 | `int32_t` | `i32` | `number` | `int` |
| `DateTimeOffset` | 16 | UTC ticks (8), offset in minutes (2), zeros (6) | `DateTimeOffset` | `DateTimeOffset` | `Date` | `datetime` |
| `Guid` | 16 | As .NET holds it: the first three groups are little-endian | `Guid` | `Guid` | `string` | `UUID` |
| `Bytes32` | 32 | The bytes | `Bytes32` | `[u8; 32]` | `Uint8Array` | `bytes` |
| `Snowflake` | 8 | Integer | `uint64_t` | `u64` | `bigint` | `int` |
| an enum | | Its underlying type | Constants of that type | A struct with constants | A union type and an object with its values | An `IntEnum` or `IntFlag` |

### Moments

- **TypeScript**: every `Date` can be sent, as UTC. What was read is a `DateTime`, a `Date` that also has `ticks` and `kind`,
  because a `Date` counts milliseconds only. `DateTimeOffset` adds `offsetMinutes`.
- **Rust**: `DateTime` converts from and to `SystemTime` and milliseconds since 1970, and prints as ISO 8601. `now()` and
  `SystemTime` need an operating system.
- **C**: `date_time_from_unix_ms` and `date_time_to_unix_ms`.
- **Python**: every `datetime` with a time zone can be sent; one without is refused, as nobody knows what it means. What was
  read is a `DateTime`, a `datetime` in UTC that also has `ticks` and `kind`, because a `datetime` counts microseconds only.
  What is calculated from it is a plain moment in UTC again. A `DateTimeOffset` is a `datetime` in the time zone of its offset.

A `DateTime` of the kind `Local` or `Unspecified` does not say how far it is from UTC, so the conversions take it as UTC. Send
UTC.

### Enums

Values without a name are kept as they are, so a host may add some. In C an enum is an integer of the right size next to
constants such as `LOGIN_STATUS_BANNED`. Enums with `[Flags]` can be combined: `number` or `bigint` in TypeScript, `|` and
`contains` in Rust, `|` and `in` in Python.

In Python, `LoginStatus(7)` is a `LoginStatus` even when 7 has no name. Compare such values with `==`: `is` is only right for
those with a name.

### Decimals

A `Decimal` in Python keeps the sign, the digits and the zeros at the end, as .NET does. One that needs more than the 96 bits
or 28 decimal places of .NET is refused instead of rounded: call `round` first. The other languages have no such type, so they
get the parts or the bytes.

Python refuses to read a decimal or a moment that no .NET program can have, such as one after the year 9999. Nalix does not
look.

### GUIDs

A `string` in TypeScript, in the usual form with hyphens, and a `uuid.UUID` in Python. Rust prints and parses them, C has
`guid_format` and `guid_parse`.

## Values of variable size

| C# | On the wire | C | Rust | TypeScript | Python |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `string` | Length in bytes, UTF-8 | `Text` | `String` | `string` | `str` |
| `BufferLease`, and collections of `byte` | Length, bytes | `ByteArray` | `Vec<u8>` | `Uint8Array` | `bytes` |
| A collection of `T` | Count, elements | `Int32Array`, `TextArray`, ... | `Vec<T>` | `T[]` | `list[T]` |
| `Dictionary<K, V>` | Count, pairs of key and value | `Int32TextMap`, ... | `Vec<(K, V)>` | `Map<K, V>` | `dict[K, V]` |
| `T?` of a value type | 0, or 1 and the value | `OptionalInt32`, ... | `Option<T>` | `T \| null` | `T \| None` |

Collections are `T[]`, `List<T>`, `IReadOnlyList<T>`, `HashSet<T>`, `Queue<T>`, `Stack<T>`, `ImmutableArray<T>`,
`Memory<T>` and `ReadOnlyMemory<T>`. In C, a collection of `bool` is a `ByteArray`.

All of these nest: `T`, `K` and `V` stand for any type on this page, so `Dictionary<string, List<int?>>` works too.

- Lengths and counts are `int32`. -1 stands for null and 0 for empty; both are followed by nothing.
- C keeps null apart from empty. Rust, TypeScript and Python read null as empty and write empty.
- Rust and C keep the pairs of a dictionary in the order they travel. A `Map` in TypeScript compares keys that are arrays
  or objects by identity.
- A `dict` in Python compares keys by value. Structures that are part of a key are frozen for that. Keys that hold a collection
  cannot be in a `dict`: there, a dictionary is a `list[tuple[K, V]]`.
- Refused as malformed: a length below -1 or beyond the end of the data, and a nullable marker other than 0 or 1.
- Text that is not UTF-8 is refused by Rust and Python. TypeScript puts U+FFFD where it is wrong, as Nalix does, and C leaves
  the bytes as they are.
- Refused, too: anything after the last member of a packet.

## Structures

| C# | On the wire |
| :--- | :--- |
| A class or struct with `[GenerateFormatter]`, also a generic one | Its members, as those of a packet but without a header |
| A struct without it that holds only plain values, such as `Vector3` | Its memory: members in the order of declaration, with the padding of .NET |
| A tuple of plain values that is a member itself, such as `(int, bool)` | Its memory, in which .NET moves the largest items to the front |
| Any other tuple of 2 to 5 items | Its items |

C and Rust get a struct for each, TypeScript an interface, Python a dataclass. Names are those in C#, `PageOfItem` for `Page<Item>`, and
`Int32StringTuple` for `(int, string)`. Padding is written as zeros and skipped when read; it has no member.

Nalix itself needs a call of `FormatterProvider.RegisterAllFormatters<T>()` before it can write structs without
`[GenerateFormatter]` inside collections.

## Not supported

NxProto stops and names every member of a type that is not listed above. Guessing a layout would produce packets the host
misreads.

| Type | Use instead |
| :--- | :--- |
| Classes without `[GenerateFormatter]`, interfaces, `object` | A class with it |
| Arrays with several dimensions | An array of arrays |
| Structs with `[StructLayout]` of a set size or with set offsets | One with `[GenerateFormatter]` |
| Tuples of plain values with `decimal`, `DateTimeOffset` or a nullable value | A struct with `[GenerateFormatter]`: .NET does not say how it lays them out |
| Types that contain themselves | A list of items that refer to each other by number |
