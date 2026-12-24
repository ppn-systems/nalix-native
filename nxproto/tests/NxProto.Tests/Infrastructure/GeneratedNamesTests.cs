// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;
using NxProto.Domain;
using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;
using NxProto.Infrastructure.Generators.C;
using NxProto.Infrastructure.Generators.Python;
using NxProto.Infrastructure.Generators.Rust;
using NxProto.Infrastructure.Generators.TypeScript;
using Xunit;

namespace NxProto.Tests.Infrastructure;

/// <summary>
/// Names that generated code has in common in every language.
/// </summary>
public sealed class GeneratedNamesTests
{
    private readonly ICodecGenerator[] _generators =
        [new CCodecGenerator(), new RustCodecGenerator(), new TypeScriptCodecGenerator(), new PythonCodecGenerator()];

    [Fact]
    public void GeneratedCode_DoesNotRepeatTheNameOfTheProtocol() => Assert.All(this.Sources(), source =>
        Assert.DoesNotContain("nalix", source, StringComparison.OrdinalIgnoreCase));

    [Fact]
    public void Packets_HaveTheSameMembersInEveryLanguage() => Assert.All(this.Sources(), source =>
        Assert.All(["encode", "decode", "OPCODE", "MIN_SIZE", "PacketHeader"], name =>
            Assert.Contains(name, source, StringComparison.Ordinal)));

    [Theory]
    [InlineData("c", "AnyPacket", "PacketHeader", "NxReader", "Text", "TextArray", "Int32TextMap", "Int32TextEntry", "OptionalInt32", "Guid")]
    [InlineData("rust", "AnyPacket", "PacketHeader", "PacketError", "String", "Vec", "Option", "Result", "Reader")]
    [InlineData("ts", "AnyPacket", "decodePacket", "encoder", "decoder", "Object", "PacketHeader", "WireReader", "Uint8Array", "Map", "Math", "DataView")]
    [InlineData("python", "Any", "AnyPacket", "decode_packet", "PacketHeader", "None", "UUID", "ValueError", "Union", "_Reader", "int", "class")]
    public void TypesTheCodeNeedsItself_AreRefused(string generator, params string[] names) => Assert.All(names, name =>
    {
        PacketSchema user = Packets.Create("User", 1,
            ("Id", new WireType.Opaque(OpaqueKind.Guid)),
            ("Tags", new WireType.Sequence(new WireType.Text())),
            ("Names", new WireType.Map(Packets.Int32, new WireType.Text())),
            ("Level", new WireType.Nullable(Packets.Int32)));

        Assert.StartsWith(name + ": the generated code has a type of this name", this.Refuse(generator, user, Packets.Create(name, 2)), StringComparison.Ordinal);
        PacketSchema owner = Packets.Create("Owner", 2, ("Part", new WireType.Composite(name, [new WireField("Id", Packets.Int32)])));
        Assert.StartsWith(name + ": the generated code has a type of this name", this.Refuse(generator, user, owner), StringComparison.Ordinal);
    });

    [Fact]
    public void TypesTheCodeDoesNotNeed_KeepTheirNames()
        => Assert.NotEmpty(new CCodecGenerator().Generate([Packets.Create("Text", 1, ("Id", Packets.Int32)), Packets.Create("Guid", 2)]));

    [Fact]
    public void Documentation_IsRepeatedInEveryLanguage()
    {
        PacketSchema packet = new("Probe", 1,
        [
            WireField.Header,
            new WireField("Color", new WireType.Enumeration(
                "Color", new WireType.Scalar(ScalarKind.UInt8), [new WireEnumValue("Red", 1, "About Red.")]) { Summary = "About Color." })
            {
                Summary = "About the field."
            },
            new WireField("Part", new WireType.Composite("Part", [new WireField("Id", Packets.Int32) { Summary = "About Id." }])
            {
                Summary = "About Part."
            })
        ])
        {
            Summary = "About Probe."
        };

        Assert.All(_generators, g => Assert.All(
            ["About Probe.", "About Color.", "About Red.", "About the field.", "About Part.", "About Id."],
            text => Assert.Contains(text, g.Generate([packet])[0].Content, StringComparison.Ordinal)));
    }

    [Theory]
    [InlineData("c")]
    [InlineData("rust")]
    [InlineData("python")]
    public void MembersThatBecomeTheSame_AreRefused(string generator)
    {
        PacketSchema packet = Packets.Create("Sample", 1, ("UserId", Packets.Int32), ("User_Id", Packets.Int32));

        Assert.Equal("Sample: 'UserId' and 'User_Id' have the same name in the generated code", this.Refuse(generator, packet));
    }

    [Fact]
    public void PacketsWhoseFunctionsBecomeTheSame_AreRefusedInC()
        => Assert.Equal(
            "'HttpCall' and 'HTTPCall' have the same name in the generated code",
            this.Refuse("c", Packets.Create("HttpCall", 1), Packets.Create("HTTPCall", 2)));

    private string Refuse(string generator, params PacketSchema[] packets) => Assert.Single(
        Assert.Throws<InvalidContractException>(() => _generators.Single(g => g.Id == generator).Generate(packets)).Problems);

    // The first file for C is the header, for the others the module.
    private IEnumerable<string> Sources()
    {
        PacketSchema packet = Packets.Create("Sample", 1,
            ("Id", new WireType.Opaque(OpaqueKind.Guid)), ("Name", new WireType.Text()), ("Scores", new WireType.Sequence(Packets.Int32)));
        return _generators.Select(g => g.Generate([packet])[0].Content);
    }
}
