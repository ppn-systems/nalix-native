// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NXProto.Core.Contracts;
using NXProto.Core.Models;

namespace NXProto.Engine.Generators.TypeScript;

/// <summary>
/// Generates a TypeScript module without dependencies, for browsers and Node.js, and its tests.
/// </summary>
public sealed class TypeScriptGenerator : ICodeGenerator
{
    /// <inheritdoc/>
    public string LanguageName => "TypeScript";

    /// <inheritdoc/>
    public IReadOnlyList<string> Aliases { get; } = ["ts"];

    /// <inheritdoc/>
    public IReadOnlyList<GeneratedFile> Generate(IReadOnlyList<PacketSchema> packets)
    {
        ArgumentNullException.ThrowIfNull(packets);
        return
        [
            new GeneratedFile("packets.ts", TypeScriptModuleFile.Write(packets), "src/"),
            new GeneratedFile("packets.test.ts", TypeScriptTestFile.Write(packets), "tests/")
        ];
    }
}
