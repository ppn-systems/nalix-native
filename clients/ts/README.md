# @ppnsys/nalix-sdk

The [Nalix](https://github.com/ppn-systems/nalix) client for browsers and Node.js 22 or later, with the sessions of the C#
SDK.

```bash
npm install @ppnsys/nalix-sdk
```

- **Sessions**: requests with retries and deadlines, streams, pushes as callbacks or async iterators, ping, time sync, and
  reconnects that resume the session.
- **Security**: X25519 handshake with a pinned key or trust on first use, proof of work, ChaCha20-Poly1305 and
  Salsa20-Poly1305, replay protection and rekey.
- **Typed packets**: classes generated from your C# contracts, or JSON.
- **Plain**: ES modules on the `WebSocket` of the platform, no polyfills. The only dependencies are the `@noble`
  cryptography packages.

Version 0.4 targets Nalix 14.4.5.

[Guide](https://github.com/ppn-systems/nalix-native/blob/main/docs/guides/typescript.md) ·
[Compatibility](https://github.com/ppn-systems/nalix-native/blob/main/docs/compatibility.md) ·
[Changes](https://github.com/ppn-systems/nalix-native/blob/main/clients/ts/CHANGELOG.md)

Licensed under the Apache License, Version 2.0.
