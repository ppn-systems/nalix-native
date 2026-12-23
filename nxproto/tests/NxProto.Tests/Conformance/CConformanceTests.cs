// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Tests.Conformance.Drivers;
using Xunit;

namespace NxProto.Tests.Conformance;

public sealed class CConformanceTests : WireConformance
{
    [Fact]
    public async Task Codecs_AgreeWithNalix()
    {
        List<PacketType> types = await GenerateAsync("c");
        await File.WriteAllTextAsync(Path.Combine(Folder, "driver.c"), CDriver.Create(SchemasOf(types)));
        await File.WriteAllTextAsync(Path.Combine(Folder, "header.cpp"), "#include \"include/packets.h\"\n");
        string[] options = ["-std=c99", "-Wall", "-Wextra", "-Werror", "-g", "-fsanitize=address,undefined", "-fno-sanitize-recover=all", "-Iinclude"];
        _ = await Task.WhenAll(
            RunAsync("gcc", [.. options, "src/packets.c", "driver.c", "-o", "driver"]),
            RunAsync("gcc", [.. options, "src/packets.c", "tests/packets_test.c", "-o", "packets_test"]),
            RunAsync("gcc", ["-pedantic", .. options, "-I" + ClientHeaders, "-fsyntax-only", "src/packets_client.c"]),
            RunAsync("g++", ["-Wall", "-Wextra", "-Werror", "-fsyntax-only", "header.cpp"]));

        _ = await RunAsync(Path.Combine(Folder, "packets_test"), []);
        await CheckAsync(types, hasNull: true, Path.Combine(Folder, "driver"));
    }
}
