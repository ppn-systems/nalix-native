# Compatibility

## Nalix versions

The clients and NxProto are built for and tested against **Nalix 14.4.5**.

| Host | |
| :--- | :--- |
| 14.4.4 and later 14.4 versions | Everything works |
| Before 14.4.4 | Resuming a session is refused, because the proof of the host changed. The clients then run a full handshake. |

## Platforms

| Platform | Client | Transports | Checked by |
| :--- | :--- | :--- | :--- |
| Browsers | [TypeScript](../clients/ts) | WebSocket | The same code as on Node.js; the CI does not run a browser |
| Node.js 22 and later | [TypeScript](../clients/ts) | WebSocket | Tests, also against a host |
| Linux x64 | [Native](../clients/native) | TCP, WebSocket, TLS | Tests, also against a host |
| Linux ARM64, Windows x64, macOS ARM64 | [Native](../clients/native) | TCP, WebSocket, TLS | Tests |
| Android ARM64, iOS ARM64 | [Native](../clients/native) | TCP, WebSocket, TLS | Build only, not run on a device |
| Python 3.10 and later, on Linux x64 and ARM64, Windows x64, macOS ARM64 | [Python](../clients/python) | TCP, WebSocket, TLS | Tests, on Linux x64 also against a host |
| Python 3.10 and later, on macOS x64 | [Python](../clients/python) | TCP, WebSocket, TLS | Build only |
| Microcontrollers | [Generated C code](guides/generated-code.md) alone | None | Tests of that code on Linux x64 |

UDP is not supported.

## Tools

| | Needs |
| :--- | :--- |
| Native client | The released libraries need nothing but Windows, macOS 11, or Linux with glibc 2.28 (Debian 10, Ubuntu 20.04, RHEL 8) or later. Rust 1.85 to build it. |
| Python client | Python 3.10 on the systems of the native client; Rust 1.85 to build it |
| TypeScript client | An ES2022 runtime with `WebSocket` |
| NxProto | The released programs are native code for Windows x64, and Linux and macOS on x64 and ARM64. The .NET 10 SDK has to be installed for them to read contracts. |
| Generated C | C99, or C++ |
| Generated Rust | Rust 1.81, without `std` too; `alloc` only for packets of variable size |
| Generated TypeScript | ES2020 |
