// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;
using NxProto.Domain.Schemas;

namespace NxProto.Infrastructure.Generators.Python;

/// <summary>
/// Generates a Python module that needs only the standard library, from Python 3.10 on, and its tests. Services get a second
/// module that needs the client.
/// </summary>
public sealed class PythonCodecGenerator : ICodecGenerator
{
    /// <inheritdoc/>
    public string Language => "Python";

    /// <inheritdoc/>
    public string Id => "python";

    /// <inheritdoc/>
    public IReadOnlyList<GeneratedFile> Generate(IReadOnlyList<PacketSchema> packets, IReadOnlyList<ServiceSchema> services)
    {
        ArgumentNullException.ThrowIfNull(packets);
        ArgumentNullException.ThrowIfNull(services);

        // A member hides a type of the same name from those after it. Only a type in lower case can have the name of one.
        GeneratedNames.Check(
            packets,
            [.. PythonNaming.Types, .. PythonNaming.MembersIn(packets), .. services.Select(PythonClientTemplate.AsyncName)],
            name => name, PythonNaming.Member, PythonNaming.Constant, services, c => [PythonNaming.Method(c.Name)]);
        return
        [
            new GeneratedFile("src/packets.py", PythonModuleTemplate.Render(packets)),
            .. services.Count > 0 ? [new GeneratedFile("src/packets_client.py", PythonClientTemplate.Render(services))] : Array.Empty<GeneratedFile>(),
            new GeneratedFile("tests/test_packets.py", PythonTestTemplate.Render(packets))
        ];
    }
}
