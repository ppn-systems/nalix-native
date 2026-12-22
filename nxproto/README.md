# NXProto - Protocol Contract Code Generator

**NXProto** is the high-performance, modular protocol code generation engine for the Nalix messaging framework. It analyzes C# binary packet contracts via Roslyn compilation workspaces or reflection metadata and emits zero-dependency, native, wire-compatible bindings for:

- **C** (C99, also as C++; no dependencies besides the standard library, fit for microcontrollers)
- **Rust** (no dependencies, works with `no_std`)
- **TypeScript** (browsers and Node.js, no dependencies)

Contracts with a type that has no wire mapping are refused, with a list of the members concerned. The mappings are in [docs/SPECIFICATION.md](../docs/SPECIFICATION.md).

## Design

```plaintext
C# project  -> RoslynProjectAnalyzer      \                                                    / CGenerator
                                            ContractType -> WireTypeResolver -> PacketSchema -> - RustGenerator
.dll        -> ReflectionAssemblyAnalyzer /                                    (WireType)      \ TypeScriptGenerator
```

- **`NXProto.Core`** is the domain: `PacketSchema`, `FieldSchema` and `WireType`, which says how a value travels and knows neither C# nor a target language. The contracts are `IContractAnalyzer`, `ICodeGenerator` and `IGeneratorFactory`.
- **`NXProto.Engine`**
  - `Analysis`: two readers that only describe what they find, and one place each for the mapping from C# to the wire (`WireTypeResolver`), for building schemas (`PacketSchemaBuilder`) and for opcodes (`OpCodeEvaluator`).
  - `Generators/<Language>`: one class for the types of the language and one for each file it writes.
- **`NXProto.Cli`** is the `nxproto` executable: `CommandLineParser` and `GenerationRunner`.

To support another C# type, add it to `WireTypeResolver`. To support another language, implement `ICodeGenerator`, register it in `GeneratorFactory` and add an option to `CommandLineParser`.

## Tests

- `NXProto.Core.Tests`, `NXProto.Engine.Tests`, `NXProto.Cli.Tests`: unit tests.
- `NXProto.IntegrationTests`: generates code for a packet with every supported type (`NXProto.TestContracts`), compiles it, and lets it decode and re-encode packets that Nalix wrote, as well as damaged ones. Needs gcc, rustc and Node.js 22.18 or later.

The generated files include tests of their own.

## Usage

```bash
# Display help
dotnet run --project nxproto/src/NXProto.Cli -- --help

# Generate C, Rust, and TypeScript bindings from a C# contract project
dotnet run --project nxproto/src/NXProto.Cli -- \
  --project ./path/to/Contracts.csproj \
  --c-out ./dist/c \
  --rust-out ./dist/rust \
  --ts-out ./dist/ts

# Or from a compiled assembly, with its dependencies next to it (dotnet publish)
dotnet run --project nxproto/src/NXProto.Cli -- \
  --assembly ./publish/Contracts.dll \
  --c-out ./dist/c \
  --rust-out ./dist/rust \
  --ts-out ./dist/ts
```

## Running Tests

```bash
dotnet test nxproto/NXProto.slnx
```
