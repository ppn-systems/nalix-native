# Interop tests

[`Nalix.InteropHost`](Nalix.InteropHost) is a real Nalix host that echoes packets and streams numbers.
[`with-interop-host.sh`](with-interop-host.sh) starts it, runs a command against it and stops it again. It needs the
.NET 10 SDK.

| Client | Command, in its folder |
| :--- | :--- |
| Rust | `../../tests/with-interop-host.sh cargo test --test interop` |
| C ABI | `../../tests/with-interop-host.sh tests/c/run.sh` |
| TypeScript | `../../tests/with-interop-host.sh npm test` |

Without the host, the clients skip these tests.
