<p align="center">
  <img src="docs/assets/logo.png" alt="Nalix Native" width="160">
</p>

<h1 align="center">Nalix Native</h1>

<p align="center">Clients for <a href="https://github.com/ppn-systems/nalix">Nalix</a> hosts, for everything that is not .NET.</p>

<p align="center">
  <a href="https://github.com/ppn-systems/nalix-native/actions/workflows/ci-client-native.yml"><img src="https://github.com/ppn-systems/nalix-native/actions/workflows/ci-client-native.yml/badge.svg" alt="Native client"></a>
  <a href="https://github.com/ppn-systems/nalix-native/actions/workflows/ci-client-ts.yml"><img src="https://github.com/ppn-systems/nalix-native/actions/workflows/ci-client-ts.yml/badge.svg" alt="TypeScript client"></a>
  <a href="https://github.com/ppn-systems/nalix-native/actions/workflows/ci-nxproto.yml"><img src="https://github.com/ppn-systems/nalix-native/actions/workflows/ci-nxproto.yml/badge.svg" alt="NxProto"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache_2.0-blue" alt="License: Apache 2.0"></a>
</p>

Nalix is a real-time messaging framework for .NET. This repository lets applications in other languages talk to its
hosts, with the same sessions, security and packet types as the C# SDK.

| Project | What it is | For |
| :--- | :--- | :--- |
| [Native client](clients/native) | One core written in Rust, with a C ABI | Rust, C, C++, Go, Swift, Kotlin and others, on Linux, Windows, macOS, Android and iOS |
| [TypeScript client](clients/ts) | `@ppnsys/nalix-sdk` | Browsers and Node.js |
| [NxProto](nxproto) | A code generator | Turning C# packet contracts into C, Rust and TypeScript |

## What the clients do

- **Sessions**: requests with retries and deadlines, streams of replies, pushes, ping and time sync, and reconnects that
  resume the session.
- **Security**: X25519 handshake with a pinned key or trust on first use, proof of work, authenticated encryption, replay
  protection and key rotation.
- **Typed packets**: the classes NxProto generates are sent and received as they are.

They speak the protocol of **Nalix 14.4.5** and are tested against a real host. See [compatibility](docs/compatibility.md).

## Where to start

| You want to | Read |
| :--- | :--- |
| connect from a web page or Node.js | [TypeScript guide](docs/guides/typescript.md) |
| connect from Rust | [Rust guide](docs/guides/rust.md) |
| connect from C or another language | [C guide](docs/guides/c.md) |
| generate code from your C# packets | [NxProto guide](docs/guides/nxproto.md) |
| understand the design or the protocol | [Documentation](docs/README.md) |

## Community

[Contributing](CONTRIBUTING.md) · [Security policy](SECURITY.md) · [Code of conduct](CODE_OF_CONDUCT.md)

## License

Copyright (c) 2025-2026 PPN Corporation. Licensed under the [Apache License, Version 2.0](LICENSE).
