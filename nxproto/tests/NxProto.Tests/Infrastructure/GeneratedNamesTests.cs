// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;
using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;
using NxProto.Infrastructure.Generators.C;
using NxProto.Infrastructure.Generators.Rust;
using NxProto.Infrastructure.Generators.TypeScript;
using Xunit;

namespace NxProto.Tests.Infrastructure;

/// <summary>
/// Names that generated code has in common in every language.
/// </summary>
public sealed class GeneratedNamesTests
{
    private readonly ICodecGenerator[] _generators = [new CCodecGenerator(), new RustCodecGenerator(), new TypeScriptCodecGenerator()];

    [Fact]
    public void GeneratedCode_DoesNotRepeatTheNameOfTheProtocol() => Assert.All(this.Sources(), source =>
        Assert.DoesNotContain("nalix", source, StringComparison.OrdinalIgnoreCase));

    [Fact]
    public void Packets_HaveTheSameMembersInEveryLanguage() => Assert.All(this.Sources(), source =>
        Assert.All(["encode", "decode", "OPCODE", "MIN_SIZE", "PacketHeader"], name =>
            Assert.Contains(name, source, StringComparison.Ordinal)));

    // The first file for C is the header, for the others the module.
    private IEnumerable<string> Sources()
    {
        PacketSchema packet = Packets.Create("Sample", 1,
            ("Id", new WireType.Opaque(OpaqueKind.Guid)), ("Name", new WireType.Text()), ("Scores", new WireType.Sequence(Packets.Int32)));
        return _generators.Select(g => g.Generate([packet])[0].Content);
    }
}
