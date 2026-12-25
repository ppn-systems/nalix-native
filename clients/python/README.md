# nalix

The [Nalix](https://github.com/ppn-systems/nalix) client for Python 3.10 or later. It is the Rust client of this
repository, compiled into the package, with Python types around it.

```bash
pip install nalix
```

```python
import nalix

with nalix.Session("wss://example.com/ws/") as session:
    reply = session.request(nalix.Packet(0x0200, b"hello"))
```

- **Transports**: `tcp://`, `ws://` and `wss://`.
- **Security**: X25519 handshake with a pinned key or trust on first use, proof of work, ChaCha20-Poly1305 and
  Salsa20-Poly1305, replay protection and rekey.
- **Sessions**: requests with retries and deadlines, streams, pushes as callbacks or iterators, ping, time sync, and
  reconnects that resume the session.
- **Threads and asyncio**: calls do not hold the GIL while they wait, and `nalix.aio` has the same session for `asyncio`.
- **Typed**: classes generated from your C# contracts, and type hints for everything.

Version 0.4 targets Nalix 14.4.5.

[Guide](https://github.com/ppn-systems/nalix-native/blob/main/docs/guides/python.md) ·
[Compatibility](https://github.com/ppn-systems/nalix-native/blob/main/docs/compatibility.md) ·
[Changes](https://github.com/ppn-systems/nalix-native/blob/main/clients/python/CHANGELOG.md)

Licensed under the Apache License, Version 2.0.
