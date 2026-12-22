// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;
using NxProto.Domain.Schemas;

namespace NxProto.Infrastructure.Generators.Rust;

/// <summary>
/// Generates a Rust module and its tests. The module works without std.
/// </summary>
public sealed class RustCodecGenerator : ICodecGenerator
{
    /// <inheritdoc/>
    public string Language => "Rust";

    /// <inheritdoc/>
    public string Id => "rust";

    /// <inheritdoc/>
    public IReadOnlyList<GeneratedFile> Generate(IReadOnlyList<PacketSchema> packets)
    {
        ArgumentNullException.ThrowIfNull(packets);
        GeneratedNames.Check(packets, RustNaming.Types, name => name, RustNaming.Field);
        return
        [
            new GeneratedFile("src/packets.rs", RustModuleTemplate.Render(packets)),
            new GeneratedFile("src/packets_tests.rs", RustTestTemplate.Render(packets))
        ];
    }
}
