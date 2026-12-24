# Contributing

Thank you for helping. Questions, bugs and ideas are welcome as
[issues](https://github.com/ppn-systems/nalix-native/issues), except vulnerabilities, for which there is the
[security policy](SECURITY.md). Everyone is expected to follow the [code of conduct](CODE_OF_CONDUCT.md).

## Finding your way

| Folder | Content |
| :--- | :--- |
| [`clients/native`](clients/native) | The native client: Rust and the C ABI |
| [`clients/python`](clients/python) | The Python package around the native client |
| [`clients/ts`](clients/ts) | The TypeScript client |
| [`nxproto`](nxproto) | The code generator |
| [`examples`](examples) | Contracts and the code generated from them |
| [`tests`](tests) | A Nalix host for interop tests |
| [`docs`](docs/README.md) | Guides and reference; start with the [architecture](docs/architecture.md) |

You need Rust, Python 3.10 or later, Node.js 22.18 or later, the .NET 10 SDK, and gcc or clang, each only for the parts that use it.

## Checking a change

NxProto:

```bash
dotnet test nxproto/NxProto.slnx
```

Native client:

```bash
cd clients/native && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test && tests/c/run.sh
```

Python client, in a virtual environment:

```bash
cd clients/python && pip install maturin pytest mypy && maturin develop && python -m pytest && mypy
```

TypeScript client:

```bash
cd clients/ts && npm ci && npm test
```

A change to a session also has to pass the [interop tests](tests/README.md).

## Rules

- **The C# SDK is the reference.** Names, behavior and the place of a class follow it, in the style of the language.
- **Both clients change together**, native and TypeScript, unless a platform rules it out. Say so in the pull request then.
  What the native client gains, the Python package offers too.
- **Dependencies between folders point one way.** The [architecture](docs/architecture.md) says which.
- **Generated code is not edited.** Change the generator or the contracts, then run `scripts/generate-code.sh` and commit
  the result; the CI compares.
- **Every fix comes with a test** that fails without it.
- **Documentation is part of the change.** READMEs introduce, guides explain, and the changelog of the project says what
  is different for users.

## Releases

For maintainers. Everything is released together, under one version.

1. Every commit on `main` updates the draft of the next version on the
   [releases](https://github.com/ppn-systems/nalix-native/releases) page: the notes, the `nxproto` programs, the libraries
   for C and the Python wheels, tried on each platform. A file is there as soon as it is built.
2. **Publish the draft** once it has every file you want: fifteen, five each of `nxproto`,
   `libnalix` and the Python wheels. That creates the tag, and the packages go to npm, crates.io and
   PyPI. Files that are built later are added too, unless the repository has immutable
   releases, which nothing can be added to. Run the workflow *Publish* again then, to send late wheels to PyPI.
3. Set the next version, with a new section in the changelogs:

   ```bash
   scripts/version.py 1.2.3
   ```

As long as the version stays one that is released, commits on `main` are tested and nothing more. The secrets `NPM_TOKEN`,
`CARGO_REGISTRY_TOKEN` and `PYPI_TOKEN` allow publishing to the registries. Where one is missing that step ends with a
warning; run the workflow *Publish* with the tag once it is there. It also takes the tag of a draft, to send the packages
first.

The CI runs only what a change can affect. `python3 .github/scripts/ci_plan.py` prints the parts, and a new folder has to be
added there. `CI OK` is the check that a pull request needs.

## Pull requests

Branch off `main` and keep one subject per pull request. Commit messages follow
[Conventional Commits](https://www.conventionalcommits.org), with the project as scope and `!` for breaking changes, for
example `feat(native): add streams` or `refactor(nxproto)!: rename the options`.

Contributions are licensed under the [Apache License, Version 2.0](LICENSE), like the project.
