# Nalix Native Architecture Specification

## 1. System Overview

Nalix Native is a unified cross-platform native SDK and tooling repository designed for the Nalix binary messaging protocol.

The repository is partitioned into two primary functional components:
1. **Transport Sessions (`clients/`):** One native core in Rust with a C ABI, and one TypeScript SDK for browsers and Node.js, both mirroring the Nalix C# SDK (`TransportSession`, `WebSocketSession`, `TcpSession`) with correlated requests, event subscriptions, status codes, and resilient connection lifecycles.
2. **Protocol Generator (`nxproto/`):** A Domain-Driven Design (DDD) utility partitioned into decoupled assemblies adhering to SOLID principles for analyzing C# contracts and generating wire-compatible C, Rust, and TypeScript data models.

```mermaid
graph TD
    subgraph Clients ["Client SDKs (Transport Sessions)"]
        ClientNative["Native core (nalix-native): Rust API"]
        ClientAbi["C ABI (nalix.h): C, C++, Go, Swift, Kotlin, ..."]
        ClientAbi --> ClientNative
        ClientTS["TypeScript Client SDK: WebSocketSession (@ppnsys/nalix-sdk)"]
    end

    subgraph Tooling ["Protocol Code Generator (nxproto)"]
        CLI["NXProto.Cli (Console Executable nxproto)"]
        Core["NXProto.Core (Domain Contracts & Models)"]
        Engine["NXProto.Engine (Roslyn / Reflection Analyzers & Generators)"]
        CLI --> Core
        CLI --> Engine
        Engine --> Core
    end

    subgraph Outputs ["Generated Outputs & Codecs"]
        CCodecs["Generated C Codecs (packets.h / packets.c)"]
        RustCodecs["Generated Rust Codecs (packets.rs)"]
        TSCodecs["Generated TypeScript Codecs (packets.ts)"]
    end

    Tooling --> Outputs
    Outputs -.-> Clients
```

---

## 2. Client SDK Architecture

The clients follow the division of the C# solution, so that a class is found at the same place in every language:

| C# project | `clients/ts/src` | `clients/native/src` | Content |
| :--- | :--- | :--- | :--- |
| `Nalix.Abstractions` | `abstractions` | `abstractions` | Protocol enums, status codes, contracts |
| `Nalix.Environment` | `environment` | `environment` | Random numbers, clock |
| `Nalix.Codec` | `codec` | `codec` | Frames, serialization, LZ4, ciphers |
| `Nalix.SDK` | `sdk` | `sdk` | Sessions, options, handshake, resume, reconnect |
| - | - | `ffi` | The C ABI |

### 2.1 Clients
- **Native (`clients/native/`)**: the crate `nalix-native`, over TCP and WebSocket (also with TLS). Rust uses it directly; every other language uses the shared or static library through `include/nalix.h`. A protocol change is therefore made once.
- **TypeScript / Web (`clients/ts/`)**: `@ppnsys/nalix-sdk` over the WebSocket of the platform. A browser offers no sockets and loads no native library, so it has an implementation of its own.
- **C99 (`clients/c/`)**: superseded. It implements an older protocol and cannot talk to current hosts.

Both current clients are tested against a real Nalix host (`tests/InteropHost`).

### 2.2 Canonical Status Codes
Error handling strictly maps to 17 standard status codes:
- `0: OK`
- `1: CANCELLED`
- `2: UNKNOWN`
- `3: INVALID_ARGUMENT`
- `4: DEADLINE_EXCEEDED`
- `5: NOT_FOUND`
- `6: ALREADY_EXISTS`
- `7: PERMISSION_DENIED`
- `8: RESOURCE_EXHAUSTED`
- `9: FAILED_PRECONDITION`
- `10: ABORTED`
- `11: OUT_OF_RANGE`
- `12: UNIMPLEMENTED`
- `13: INTERNAL`
- `14: UNAVAILABLE`
- `15: DATA_LOSS`
- `16: UNAUTHENTICATED`

### 2.3 Wire Framing Contract
All frames share the Nalix v14 6-byte Little-Endian binary header:
- `OpCode`: 2 bytes (`uint16_t` / `u16`, Little-Endian)
- `Flags`: 1 byte (`uint8_t` / `u8`)
- `Priority`: 1 byte (`uint8_t` / `u8`)
- `SequenceId`: 2 bytes (`uint16_t` / `u16`, Little-Endian)
- `Payload`: Binary buffer (`length = TotalFrame - 6`)

### 2.4 Channel Connectivity State Machine
Channels transition through deterministic states matching the client connection lifecycle:
- `IDLE`: Initial state before establishing connection or after prolonged inactivity.
- `CONNECTING`: Attempting transport connection / handshake.
- `READY`: Connection established and available for packet exchange.
- `TRANSIENT_FAILURE`: Connection lost or failed handshake, attempting backoff reconnect.
- `SHUTDOWN`: Channel has been explicitly closed and destroyed.

### 2.5 Browser and Web Support (TypeScript SDK)
The TypeScript client runs directly within web browser runtimes without external polyfills or Node.js shims:
- Operates on native `window.WebSocket` and `ArrayBuffer` / `DataView`.
- Zero third-party dependencies at runtime.
- Emits ES modules (ESM) compatible with Next.js, Vite, Webpack, Node.js, Deno, and Bun.

---

## 3. NXProto Tooling Architecture

### 3.1 Domain Layer (`NXProto.Core`)

The domain layer encapsulates all business logic, invariant verification, and data models of the protocol representation. It has zero dependencies on external NuGet packages or Roslyn compiler libraries.

```mermaid
classDiagram
    class PacketSchema {
        +string Name
        +string FullName
        +ushort OpCode
        +IReadOnlyList~FieldSchema~ Fields
        +int MinimumSize
        +bool HasVariableFields
        +Validate() void
    }

    class FieldSchema {
        +string Name
        +WireType Type
        +int Order
        +bool IsNullable
        +int MinimumSize
    }

    class WireType {
        <<abstract>>
        +int MinimumSize
        +bool IsVariable
    }

    PacketSchema "1" *-- "*" FieldSchema
    FieldSchema "1" *-- "1" WireType
    WireType <|-- Header
    WireType <|-- Scalar
    WireType <|-- Opaque
    WireType <|-- Text
    WireType <|-- Binary
    WireType <|-- Sequence
    Sequence "1" *-- "1" WireType : Element
```

`WireType` describes how a value travels and knows neither C# types nor target languages. Analyzers produce it, generators consume it.

### 3.2 Engine Layer (`NXProto.Engine`)

```mermaid
sequenceDiagram
    participant CLI as GenerationRunner
    participant Analyzer as RoslynProjectAnalyzer / ReflectionAssemblyAnalyzer
    participant Builder as PacketSchemaBuilder
    participant Resolver as WireTypeResolver
    participant Generator as ICodeGenerator (C, Rust, TypeScript)

    CLI->>Analyzer: AnalyzeAsync(path)
    loop every packet
        Analyzer->>Builder: Add(name, opcode, members)
        Builder->>Resolver: Resolve(type)
    end
    Analyzer->>Builder: Build()
    Builder-->>Analyzer: schemas, or an error naming every unsupported member
    Analyzer-->>CLI: PacketSchema list
    loop every target
        CLI->>Generator: Generate(schemas)
        Generator-->>CLI: GeneratedFile list
    end
```

---

## 4. Cross-Platform Native Runtime Support

| Platform | Client | Transports | Checked by |
| :--- | :--- | :--- | :--- |
| Browsers, Node.js 22+ | `clients/ts` | WebSocket | Tests and interop on Node.js |
| Linux x64 | `clients/native` | TCP, WebSocket, TLS | Tests and interop |
| Linux ARM64, Windows x64, macOS ARM64 | `clients/native` | TCP, WebSocket, TLS | Tests in CI |
| Android, iOS | `clients/native` | TCP, WebSocket, TLS | Build in CI, no test on a device |
| Microcontrollers (ESP-IDF, FreeRTOS, Zephyr) | Generated C codecs only | - | Codecs: tests on Linux x64 |
