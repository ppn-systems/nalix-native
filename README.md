# Nalix Native

[![CI](https://github.com/ppn-systems/nalix-native/actions/workflows/ci-client-native.yml/badge.svg)](https://github.com/ppn-systems/nalix-native/actions)
[![Target Runtime](https://img.shields.io/badge/.NET-10.0-blue)](https://dotnet.microsoft.com)
[![License](https://img.shields.io/badge/license-Apache_2.0-blue)](LICENSE)

Nalix Native holds the clients of the Nalix binary messaging protocol for everything that is not .NET, for **Nalix 14.4.5** hosts:

- [`clients/native`](clients/native): one core written in Rust, for Linux, Windows, macOS, Android and iOS. Rust uses it directly; C, C++, Go, Swift, Kotlin and others use its C ABI.
- [`clients/ts`](clients/ts): the TypeScript SDK for browsers and Node.js.
- [`nxproto`](nxproto): the generator that turns C# packet contracts into C, Rust and TypeScript.

---

## Documentation

- [Architecture Specification](docs/ARCHITECTURE.md): Domain-Driven Design (DDD), SOLID principles, transport sessions, and Roslyn/Reflection analysis pipelines.
- [Wire Protocol & Type Specification](docs/SPECIFICATION.md): Nalix v14 6-byte header, opcode discovery, primitive and complex type mappings.
- [Integration Guide](docs/INTEGRATION.md): How to use generated packets in C (also on microcontrollers) and Rust.

---

## Monorepo Layout

```plaintext
nalix-native/
├── clients/                      # Client SDKs, divided like the C# solution
│   ├── native/                   # Native core (crate nalix-native) and its C ABI
│   │   ├── src/                  # abstractions, environment, codec, sdk, ffi
│   │   ├── include/nalix.h       # C ABI
│   │   └── tests/                # Session, C ABI and interop tests
│   ├── ts/                       # TypeScript / Web SDK (@ppnsys/nalix-sdk)
│   │   ├── src/                  # abstractions, environment, codec, sdk
│   │   └── tests/                # Unit and interop tests
│   └── c/                        # Superseded C99 SDK: does not work with current hosts
│
├── nxproto/                      # Protocol contract code generator (C#, C, Rust, TypeScript)
│   ├── src/
│   │   ├── NXProto.Core/         # Domain models, value objects, protocol contracts
│   │   ├── NXProto.Engine/       # Analysis (Roslyn, Reflection) & Generators (C, Rust, TypeScript)
│   │   └── NXProto.Cli/          # Command-line tool executable (nxproto)
│   ├── tests/
│   │   ├── NXProto.Core.Tests/   # Domain logic & schema unit tests
│   │   ├── NXProto.Engine.Tests/ # Generator & analyzer unit tests
│   │   ├── NXProto.Cli.Tests/    # CLI arguments & option parser unit tests
│   │   ├── NXProto.TestContracts/ # A packet with every supported type
│   │   └── NXProto.IntegrationTests/ # Generated code against Nalix itself
│   └── NXProto.slnx              # NXProto solution
│
├── examples/                     # Generated packet samples & round-trip tests
│   ├── c/                        # Generated C packet codecs & GCC test runner
│   ├── rust/                     # Generated Rust packet codecs & Cargo test runner
│   └── ts/                       # Generated TypeScript packet codecs & Node.js test runner
│
├── tests/                        # A real Nalix host for interop tests
├── docs/                         # Specifications and architecture documentation
└── .github/workflows/            # CI/CD verification & release automation
```

---

## Client SDK Architecture

Both clients mirror `Nalix.SDK`:

1. **Sessions:** requests matched to their responses, with retries and deadline, opcode subscriptions, ping, time sync, and reconnects that resume the session.
2. **Security:** X25519 handshake with a pinned key or trust on first use, proof of work, authenticated encryption, replay window, rekey.
3. **Status codes and connection states** are the same in every language.
4. **Wire format:** 6-byte little-endian header (`OpCode`, `Flags`, `Priority`, `SequenceId`), LZ4 compression.

---

## Quick Start & Verification

### 1. NXProto Code Generator

```bash
# Build NXProto CLI and Engine
dotnet build nxproto/src/NXProto.Cli/NXProto.Cli.csproj

# Run test suites (Core, Engine, CLI, Integration)
dotnet test nxproto/NXProto.slnx

# Run code generator against C# project or assembly
dotnet run --project nxproto/src/NXProto.Cli/NXProto.Cli.csproj -- \
    --project path/to/Contracts.csproj \
    --c-out ./dist/c \
    --rust-out ./dist/rust \
    --ts-out ./dist/ts
```

### 2. Native Client

```bash
cargo test --manifest-path clients/native/Cargo.toml
```

### 3. TypeScript Client

```bash
cd clients/ts && npm ci && npm test
```

### 4. Interop with a Real Host

[`tests/with-interop-host.sh`](tests/with-interop-host.sh) starts a Nalix host (needs the .NET SDK), runs a command against it and stops it. The READMEs of the clients show the commands.

### 5. Generated Codecs

```bash
gcc -Iexamples/c/include examples/c/src/packets.c examples/c/tests/packet_test.c -o packet_test && ./packet_test
```

```bash
cargo test --manifest-path examples/rust/Cargo.toml
```

```bash
cd examples/ts && npm ci && npm test
```

---

## License

Copyright (c) 2025-2026 PPN Corporation. All rights reserved.  
Licensed under the [Apache License, Version 2.0](LICENSE).
