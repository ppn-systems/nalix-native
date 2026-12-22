// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Tests.Conformance.Drivers;
using Xunit;

namespace NxProto.Tests.Conformance;

public sealed class RustConformanceTests : WireConformance
{
    [Fact]
    public async Task Codecs_AgreeWithNalix()
    {
        List<PacketType> types = await GenerateAsync("rust");
        await File.WriteAllTextAsync(Path.Combine(Folder, "src", "main.rs"), RustDriver.Create(SchemasOf(types)));
        string program = Path.Combine(Folder, "driver");
        _ = await Task.WhenAll(
            RunAsync("rustc", ["--edition=2021", "-Dwarnings", "src/main.rs", "-o", program]),
            RunAsync("rustc", ["--edition=2021", "-Dwarnings", "--test", "src/main.rs", "-o", "tests"]));

        _ = await RunAsync(Path.Combine(Folder, "tests"), []);
        await CheckAsync(types, hasNull: false, program);
    }
}
