// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NXProto.Core.Contracts;
using NXProto.Core.Models;

namespace NXProto.Engine.Generators.Rust;

/// <summary>
/// Generates a Rust module and its tests. The module works without std.
/// </summary>
public sealed class RustGenerator : ICodeGenerator
{
    /// <inheritdoc/>
    public string LanguageName => "Rust";

    /// <inheritdoc/>
    public IReadOnlyList<string> Aliases { get; } = ["rs"];

    /// <inheritdoc/>
    public IReadOnlyList<GeneratedFile> Generate(IReadOnlyList<PacketSchema> packets)
    {
        ArgumentNullException.ThrowIfNull(packets);
        return
        [
            new GeneratedFile("packets.rs", RustModuleFile.Write(packets), "src/"),
            new GeneratedFile("packets_tests.rs", RustTestFile.Write(packets), "src/")
        ];
    }
}
