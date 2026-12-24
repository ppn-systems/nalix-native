// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;
using NxProto.Domain.Schemas;

namespace NxProto.Infrastructure.Generators.Python;

/// <summary>
/// Generates a Python module that needs only the standard library, from Python 3.10 on, and its tests.
/// </summary>
public sealed class PythonCodecGenerator : ICodecGenerator
{
    /// <inheritdoc/>
    public string Language => "Python";

    /// <inheritdoc/>
    public string Id => "python";

    /// <inheritdoc/>
    public IReadOnlyList<GeneratedFile> Generate(IReadOnlyList<PacketSchema> packets)
    {
        ArgumentNullException.ThrowIfNull(packets);

        // A member hides a type of the same name from those after it. Only a type in lower case can have the name of one.
        GeneratedNames.Check(
            packets, [.. PythonNaming.Types, .. PythonNaming.MembersIn(packets)], name => name, PythonNaming.Member, PythonNaming.Constant);
        return
        [
            new GeneratedFile("src/packets.py", PythonModuleTemplate.Render(packets)),
            new GeneratedFile("tests/test_packets.py", PythonTestTemplate.Render(packets))
        ];
    }
}
