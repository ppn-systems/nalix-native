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

    [Fact]
    public async Task Text_IsWrittenWhole()
    {
        _ = await GenerateAsync("ts");
        await File.WriteAllTextAsync(Path.Combine(Folder, "src", "text.ts"), """
            import assert from "node:assert/strict";
            import { Collections } from "./packets.ts";

            const again = (words: unknown[]) => Collections.decode(new Collections({ words: words as string[] }).encode()).words;

            // Every length of UTF-8, half of a pair, and enough to outgrow the buffer.
            for (const text of ["", "a", "\u00e9", "\u6f22", "\u{1f600}", "\ufeffbom", "\ud800", "x\udc00y"]) {
              for (const count of [1, 7, 5000]) {
                assert.deepEqual(again([text.repeat(count), "next"]), [text.repeat(count).toWellFormed(), "next"]);
              }
            }

            // Plain JavaScript knows no types.
            assert.deepEqual(again([1234567, true, undefined, null, "next"]), ["1234567", "true", "", "", "next"]);
            """);
        _ = await RunAsync("node", ["--no-warnings", Path.Combine(Folder, "src", "text.ts")]);
    }
}
