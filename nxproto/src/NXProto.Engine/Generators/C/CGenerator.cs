// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NXProto.Core.Contracts;
using NXProto.Core.Models;

namespace NXProto.Engine.Generators.C;

/// <summary>
/// Generates C99: a header, a source file and a test program.
/// </summary>
public sealed class CGenerator : ICodeGenerator
{
    /// <inheritdoc/>
    public string LanguageName => "C";

    /// <inheritdoc/>
    public IReadOnlyList<string> Aliases { get; } = ["c99"];

    /// <inheritdoc/>
    public IReadOnlyList<GeneratedFile> Generate(IReadOnlyList<PacketSchema> packets)
    {
        ArgumentNullException.ThrowIfNull(packets);
        return
        [
            new GeneratedFile("packets.h", CHeaderFile.Write(packets), "include/"),
            new GeneratedFile("packets.c", CSourceFile.Write(packets), "src/"),
            new GeneratedFile("packet_test.c", CTestFile.Write(packets), "tests/")
        ];
    }
}
