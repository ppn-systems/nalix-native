// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Tests.Conformance.Drivers;
using Xunit;

namespace NxProto.Tests.Conformance;

public sealed class TypeScriptConformanceTests : WireConformance
{
    [Fact]
    public async Task Codecs_AgreeWithNalix()
    {
        List<PacketType> types = await GenerateAsync("ts");
        string driver = Path.Combine(Folder, "src", "driver.ts");
        await File.WriteAllTextAsync(driver, TypeScriptDriver.Create(SchemasOf(types)));

        await CheckAsync(types, hasNull: false, "node", "--no-warnings", driver);
    }
}
