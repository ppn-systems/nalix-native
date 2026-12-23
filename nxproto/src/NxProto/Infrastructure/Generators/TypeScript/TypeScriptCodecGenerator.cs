// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;
using NxProto.Domain.Schemas;

namespace NxProto.Infrastructure.Generators.TypeScript;

/// <summary>
/// Generates a TypeScript module without dependencies, for browsers and Node.js, and its tests.
/// </summary>
public sealed class TypeScriptCodecGenerator : ICodecGenerator
{
    /// <inheritdoc/>
    public string Language => "TypeScript";

    /// <inheritdoc/>
    public string Id => "ts";

    /// <inheritdoc/>
    public IReadOnlyList<GeneratedFile> Generate(IReadOnlyList<PacketSchema> packets)
    {
        ArgumentNullException.ThrowIfNull(packets);
        GeneratedNames.Check(packets, TypeScriptTypeMapper.Types, name => name, TypeScriptTypeMapper.Property, name => name);
        return
        [
            new GeneratedFile("src/packets.ts", TypeScriptModuleTemplate.Render(packets)),
            new GeneratedFile("tests/packets.test.ts", TypeScriptTestTemplate.Render(packets))
        ];
    }
}
