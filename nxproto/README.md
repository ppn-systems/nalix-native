# NxProto

Generates packet codecs in **C**, **Rust**, **TypeScript** and **Python** from the C# packet contracts of a Nalix application,
so that no one writes them twice. Interfaces with `[RpcService]` become clients that call the host.

- **Compatible**: tests let the generated code read and write what Nalix itself wrote, for every supported type.
- **Independent**: the code needs nothing but the standard library. C also fits microcontrollers and C++, Rust works
  without `std`.
- **Careful**: damaged data is refused, and a contract with a type that has no mapping is an error instead of a guess.

| | |
| :--- | :--- |
| [Guide](../docs/guides/nxproto.md) | Declaring packets and generating code |
| [Type mapping](../docs/type-mapping.md) | What every C# type becomes |
| [Architecture](../docs/architecture.md#nxproto) | The layers, and how to add a type or a language |
| [Examples](../examples) | Contracts and the code generated from them |
| [Changes](CHANGELOG.md) | |
