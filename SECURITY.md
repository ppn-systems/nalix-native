# Security policy

## Supported versions

Fixes go into the latest version of each project: the native client, the TypeScript client and NxProto.

## Reporting a vulnerability

Please do not open a public issue. Report it privately with
[a security advisory](https://github.com/ppn-systems/nalix-native/security/advisories/new) and say which version is
affected and how to reproduce the problem. Vulnerabilities in Nalix itself belong in
[its repository](https://github.com/ppn-systems/nalix/security/advisories/new).

## Using the clients safely

- **Pin the key of the server.** Without it the first key is trusted, and whoever intercepts that first connection can
  impersonate the server. If you rely on this, store the key and pin it from then on.
- **Prefer `wss://`** where other parties can see the traffic. Session encryption hides payloads, not frame headers.
- **Retry only idempotent requests.** A reply can get lost after the server has done the work.
- **Stay up to date** with the changelogs of the [native](clients/native/CHANGELOG.md) and the
  [TypeScript](clients/ts/CHANGELOG.md) client.

How sessions are protected is described in the [protocol](docs/protocol.md).
