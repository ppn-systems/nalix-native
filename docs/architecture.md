# Architecture

## Overview

```mermaid
graph LR
    Contracts["C# packet contracts"] --> NxProto
    NxProto --> Codecs["Codecs in C, Rust, TypeScript, Python"]
    Codecs --> App["Your application"]
    App --> Native["clients/native<br/>Rust, or the C ABI"]
    App --> Python["clients/python<br/>Python"]
    Python --> Native
    App --> TS["clients/ts<br/>browsers, Node.js"]
    Native -- "TCP, WebSocket" --> Host["Nalix host (.NET)"]
    TS -- "WebSocket" --> Host
```

There are two clients and not one per language. Everything that can load a library uses the native core, so a protocol
change is made once. A browser gives neither sockets nor native libraries to a page, so TypeScript has an implementation
of its own.

## Clients

The clients are divided like the C# solution. A class is found at the same place in every language, and each folder uses
only those above it. In TypeScript a test enforces this.

| Folder | C# project | Content |
| :--- | :--- | :--- |
| `abstractions` | `Nalix.Abstractions` | Packets, opcodes, reasons, status codes |
| `environment` | `Nalix.Environment` | Randomness, sequence counters |
| `codec` | `Nalix.Codec` | Protocol frames, LZ4, ciphers, key schedule |
| `sdk` | `Nalix.SDK` | Options, sessions and their extensions: handshake, resume, rekey, time sync |
| `ffi` (native only) | - | The C ABI. It translates and decides nothing. |

The Python client is no third implementation. It compiles the native client into a Python module with
[PyO3](https://pyo3.rs) and calls it directly, not through the C ABI. It translates and decides nothing: waits release the
GIL, and Python callbacks, filters and hooks run where the native client calls them.

To extend the native client:

- A transport implements `FrameTransport` and is named in `frame_transport::open`.
- A protocol exchange is a file in `sdk/transport/extensions`.

## NxProto

One project whose folders are its layers. Dependencies point inwards, which a test enforces.

```mermaid
graph TD
    CommandLine["CommandLine<br/>arguments, output, composition"] --> Infrastructure
    CommandLine --> Application
    Infrastructure["Infrastructure<br/>Roslyn, files, generators"] --> Application
    Application["Application<br/>CodecGenerationService and its ports"] --> Domain
    Domain["Domain<br/>contracts, schemas, wire types"]
```

| Layer | Holds |
| :--- | :--- |
| `Domain/Wire` | `WireType` and `WireField`: how values travel, and the names of enums. They know neither C# nor a target language. |
| `Domain/Schemas` | `PacketSchema`: a packet as generators see it, always valid. |
| `Domain/Contracts` | `PacketContract`: a packet as it is declared in C#. `PacketSchemaFactory` and `WireTypeMapper` turn it into a schema, `MemoryLayout` knows how .NET lays out what Nalix copies from memory. |
| `Application` | `CodecGenerationService`, and the ports `IContractReader`, `ICodecGenerator` and `IFileStore`. |
| `Infrastructure` | Readers for projects and assemblies on top of Roslyn, one generator per language, the disk. |
| `CommandLine` | The `nxproto` command. |

```mermaid
sequenceDiagram
    participant Service as CodecGenerationService
    participant Reader as IContractReader
    participant Factory as PacketSchemaFactory
    participant Generator as ICodecGenerator
    participant Store as IFileStore

    Service->>Reader: ReadAsync(path)
    Reader-->>Service: contracts
    Service->>Factory: Create(contracts)
    Factory-->>Service: schemas, or one error naming every problem
    loop every target
        Service->>Generator: Generate(schemas)
        Generator-->>Service: files
    end
    Service->>Store: write the files
```

Files are written last, so a failure leaves nothing half done.

The tool is published with Native AOT, so it uses no reflection: contracts are read as symbols of the C# compiler and never
loaded. The CI compares what the native program generates with the output of the tested build.

To extend NxProto:

- **A C# type**: add it to `WireTypeMapper`, to the test contracts, and to the [type mapping](type-mapping.md).
- **A language**: implement `ICodecGenerator` in a folder of `Infrastructure/Generators` and register it in `Program`. The
  option on the command line follows from its `Id`.

## Tests

| Level | Where |
| :--- | :--- |
| Units | Next to each project |
| Wire format | `nxproto/tests/NxProto.Tests/Conformance`: generated code and Nalix read and write the same random packets, damaged ones included |
| Transforms and keys | [`tests/vectors`](../tests/README.md#vectors): LZ4, ciphers, handshake and proof of work against what Nalix wrote |
| Sessions | [`tests/Nalix.InteropHost`](../tests): the clients and the C ABI against a real Nalix host |
