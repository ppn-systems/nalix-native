// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;
using NxProto.Domain.Schemas;

namespace NxProto.Infrastructure.Generators.C;

/// <summary>
/// Generates C99: a header and a source file, a test program, and a second pair of files that connects them with the client.
/// </summary>
public sealed class CCodecGenerator : ICodecGenerator
{
    /// <inheritdoc/>
    public string Language => "C";

    /// <inheritdoc/>
    public string Id => "c";

    /// <inheritdoc/>
    public IReadOnlyList<GeneratedFile> Generate(IReadOnlyList<PacketSchema> packets)
    {
        ArgumentNullException.ThrowIfNull(packets);
        GeneratedNames.Check(packets, CNaming.TypesFor(packets), CNaming.Function, CNaming.Field, CNaming.Macro);
        CNaming.CheckConstants(packets);
        return
        [
            new GeneratedFile("include/packets.h", CHeaderTemplate.Render(packets)),
            new GeneratedFile("src/packets.c", CSourceTemplate.Render(packets)),
            new GeneratedFile("include/packets_client.h", CClientTemplate.RenderHeader(packets)),
            new GeneratedFile("src/packets_client.c", CClientTemplate.RenderSource(packets)),
            new GeneratedFile("tests/packets_test.c", CTestTemplate.Render(packets))
        ];
    }
}
