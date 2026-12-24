# Interop tests

[`Nalix.InteropHost`](Nalix.InteropHost) is a real Nalix host that echoes packets and streams numbers.
[`with-interop-host.sh`](with-interop-host.sh) starts it, runs a command against it and stops it again. It needs the
.NET 10 SDK.

| Client | Command, in its folder |
| :--- | :--- |
| Rust | `../../tests/with-interop-host.sh cargo test --test interop --test services` |
| C ABI | `../../tests/with-interop-host.sh tests/c/run.sh` |
| Python | `../../tests/with-interop-host.sh python -m pytest` |
| TypeScript | `../../tests/with-interop-host.sh npm test` |

Without the host, the clients skip these tests.

## Vectors

The files in [`vectors`](vectors) hold what Nalix itself makes of many inputs. The Rust and TypeScript clients compare
themselves with them in every test run, without a host. Bytes are in hexadecimal, `-` stands for none, and `refused` for
input that Nalix does not accept.

| Line | Fields |
| :--- | :--- |
| `lz4.txt`, `good` | payload as `unit*count` pieces joined by `+`, compressed frame |
| `lz4.txt`, `damaged` | frame, result |
| `cipher.txt`, `good` | key, cipher suite, sequence number, plain packet, encrypted packet |
| `cipher.txt`, `damaged` | key, encrypted packet, result |
| `keys.txt`, `work` | nonce, difficulty, timestamp, solution |
| `keys.txt`, `resume-…` | session secret, token, time window, proof |
| `keys.txt`, others | inputs, result |

They are written again after a change to
[`VectorWriter`](Nalix.InteropHost/Vectors/VectorWriter.cs) or an upgrade of Nalix, from this folder:

```bash
dotnet run --project Nalix.InteropHost -- vectors vectors
```
