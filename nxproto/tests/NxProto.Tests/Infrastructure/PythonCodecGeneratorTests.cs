// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain;
using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;
using NxProto.Infrastructure.Generators.Python;
using Xunit;

namespace NxProto.Tests.Infrastructure;

public sealed class PythonCodecGeneratorTests
{
    private readonly PythonCodecGenerator _generator = new();

    [Fact]
    public void Generate_ProducesModuleAndTests() => Assert.Equal(
        ["src/packets.py", "tests/test_packets.py"],
        _generator.Generate([Packets.Create("Sample", 1)]).Select(f => f.Path));

    [Fact]
    public void Packets_AreDataclassesWithCodec()
    {
        string module = this.Generate(Packets.Create("SessionInit", 0, ("ClientEphemeral", new WireType.Opaque(OpaqueKind.Bytes32))));

        Assert.Contains("@dataclass(slots=True)\nclass SessionInit:", module, StringComparison.Ordinal);
        Assert.Contains("    OPCODE: ClassVar[int] = 0x0000\n    MIN_SIZE: ClassVar[int] = 38\n", module, StringComparison.Ordinal);
        Assert.Contains("    client_ephemeral: bytes = bytes(32)\n", module, StringComparison.Ordinal);
        Assert.Contains("    def encode(self) -> bytes:", module, StringComparison.Ordinal);
        Assert.Contains("    def decode(cls, data: bytes) -> SessionInit:", module, StringComparison.Ordinal);
    }

    [Fact]
    public void TheHeader_IsNoPositionalArgument() => Assert.Contains(
        "    header: PacketHeader = field(default_factory=lambda: PacketHeader(Sample.OPCODE), kw_only=True)\n    id: int = 0\n",
        this.Generate(Packets.Create("Sample", 1, ("Id", Packets.Int32))), StringComparison.Ordinal);

    [Fact]
    public void NeighbouringNumbers_AreWrittenAndReadAtOnce()
    {
        string module = this.Generate(Packets.Create("Probe", 1,
            ("First", Packets.Int32), ("Name", new WireType.Text()), ("Open", new WireType.Scalar(ScalarKind.Bool)),
            ("Mood", Packets.Enumeration("Mood", "None")), ("Wide", new WireType.Scalar(ScalarKind.Int128)), ("Last", Packets.Int32)));

        Assert.Contains("""
                    w.int32(self.first)
                    w.text(self.name)
                    w.pack("<?H", self.open, self.mood)
                    w.int128(self.wide)
                    w.int32(self.last)
            """, module, StringComparison.Ordinal);
        Assert.Contains("""
                        first=r.int32(),
                        name=r.text(),
                        open=(v := r.unpack("<?H"))[0],
                        mood=Mood(v[1]),
                        wide=r.int128(),
                        last=r.int32(),
            """, module, StringComparison.Ordinal);
    }

    [Fact]
    public void ManyNeighbours_AreWrittenOnLinesOfTheirOwn()
        => Assert.Contains("w.pack(\n            \"<iiiiiiiiiiiiiiiiiiii\",\n            self.number0,\n",
            this.Generate(Packets.Create("Probe", 1, [.. Enumerable.Range(0, 20).Select(i => ($"Number{i}", (WireType)Packets.Int32))])), StringComparison.Ordinal);

    [Theory]
    [InlineData(ScalarKind.Bool, "bool")]
    [InlineData(ScalarKind.Int32, "int")]
    [InlineData(ScalarKind.UInt64, "int")]
    [InlineData(ScalarKind.Int128, "int")]
    [InlineData(ScalarKind.Single, "float")]
    public void Sequences_AreListsOfTheirElement(ScalarKind kind, string expected) => Assert.Contains(
        $"    items: list[{expected}] = field(default_factory=list)\n",
        this.Generate(Packets.Create("Probe", 1, ("Items", new WireType.Sequence(new WireType.Scalar(kind))))), StringComparison.Ordinal);

    [Theory]
    [InlineData(OpaqueKind.Guid, "UUID", "from uuid import UUID\n")]
    [InlineData(OpaqueKind.Decimal, "Decimal", "from decimal import Context, Decimal, Inexact, InvalidOperation\n")]
    [InlineData(OpaqueKind.DateTime, "datetime", "from datetime import datetime, timedelta, timezone\n")]
    [InlineData(OpaqueKind.DateTimeOffset, "datetime", "from datetime import datetime, timedelta, timezone\n")]
    public void Values_HaveTypesOfTheStandardLibrary(OpaqueKind kind, string expected, string import)
    {
        string module = this.Generate(Packets.Create("Probe", 1, ("Value", new WireType.Nullable(new WireType.Opaque(kind)))));

        Assert.Contains($"    value: {expected} | None = None\n", module, StringComparison.Ordinal);
        Assert.Contains(import, module, StringComparison.Ordinal);
        Assert.DoesNotContain(import, this.Generate(Packets.Create("Probe", 1, ("Value", Packets.Int32))), StringComparison.Ordinal);
    }

    [Fact]
    public void Dictionaries_WhoseKeysCannotBeHashed_AreListsOfPairs()
    {
        WireType.Composite point = new("Point", [new WireField("X", Packets.Int32)]);
        WireType.Composite path = new("Path", [new WireField("Points", new WireType.Sequence(point))]);
        string module = this.Generate(Packets.Create("Probe", 1,
            ("ByPoint", new WireType.Map(point, new WireType.Text())), ("ByPath", new WireType.Map(path, new WireType.Text()))));

        Assert.Contains("    by_point: dict[Point, str] = field(default_factory=dict)\n", module, StringComparison.Ordinal);
        Assert.Contains("    by_path: list[tuple[Path, str]] = field(default_factory=list)\n", module, StringComparison.Ordinal);
        Assert.Contains("@dataclass(frozen=True, slots=True)\nclass Point:", module, StringComparison.Ordinal);
        Assert.Contains("@dataclass(slots=True)\nclass Path:", module, StringComparison.Ordinal);
    }

    [Fact]
    public void AnyPacket_HoldsThoseWithAnOpcode()
    {
        string module = this.Generate(Packets.Create("Known", 1), Packets.Create("Free", 0));

        Assert.Contains("AnyPacket: TypeAlias = Union[\n    Known,\n]\n", module, StringComparison.Ordinal);
        Assert.Contains("= {\n    Known.OPCODE: Known.decode,\n}\n", module, StringComparison.Ordinal);
        Assert.DoesNotContain("AnyPacket", this.Generate(Packets.Create("Free", 0)), StringComparison.Ordinal);
    }

    [Fact]
    public void Enums_WithoutAValueForZero_StillStartAtZero()
    {
        WireType.Enumeration large = new("Large", new WireType.Scalar(ScalarKind.UInt64), [new WireEnumValue("Most", ulong.MaxValue)]);
        string module = this.Generate(Packets.Create("Probe", 1, ("Color", Packets.Enumeration("Color", "None", "DarkRed")), ("Large", large)));

        Assert.Contains("class Color(_OpenEnum):\n    NONE = 0\n    DARK_RED = 1\n", module, StringComparison.Ordinal);
        Assert.Contains("    color: Color = Color.NONE\n", module, StringComparison.Ordinal);
        Assert.Contains("    MOST = 18446744073709551615\n", module, StringComparison.Ordinal);
        Assert.Contains("    large: Large = Large(0)\n", module, StringComparison.Ordinal);
    }

    [Fact]
    public void Flags_AreBitsWithoutASign()
    {
        WireType.Enumeration rights = new("Rights", new WireType.Scalar(ScalarKind.Int16), [new WireEnumValue("All", -1)]) { IsFlags = true };
        string module = this.Generate(Packets.Create("Probe", 1, ("Id", Packets.Int32), ("Rights", rights), ("Age", Packets.Int32)));

        // Never at once with the numbers around them: ~Rights.ALL is negative in Python and has to lose its sign.
        Assert.Contains("class Rights(IntFlag):\n    ALL = 65535\n", module, StringComparison.Ordinal);
        Assert.Contains("        w.int32(self.id)\n        w.flags(self.rights, 2)\n        w.int32(self.age)\n", module, StringComparison.Ordinal);
        Assert.DoesNotContain("IntEnum", module, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData("Class", "class_")]
    [InlineData("Int", "int_")]
    [InlineData("Encode", "encode_")]
    [InlineData("Match", "match")]
    [InlineData("HTTPPort", "http_port")]
    [InlineData("IsEndOfStream", "is_end_of_stream")]
    public void Members_AreInSnakeCase(string name, string expected) => Assert.Contains(
        $"    {expected}: str = \"\"\n", this.Generate(Packets.Create("Probe", 1, (name, new WireType.Text()))), StringComparison.Ordinal);

    [Theory]
    [InlineData("_1", "_1")]
    [InlineData("__2_", "_2")]
    [InlineData("_Hidden", "HIDDEN")]
    [InlineData("__Dunder__", "DUNDER__")]
    public void Values_HaveNoNamesThatPythonKeepsToItself(string name, string expected) => Assert.Contains(
        $"    {expected} = 0\n", this.Generate(Packets.Create("Probe", 1, ("Kind", Packets.Enumeration("Kind", name)))), StringComparison.Ordinal);

    [Fact]
    public void TypesWithTheNameOfAMember_AreRefused() => Assert.Contains(
        "kind: the generated code",
        Assert.Throws<InvalidContractException>(() => this.Generate(Packets.Create("Probe", 1, ("Kind", Packets.Enumeration("kind", "A"))))).Message,
        StringComparison.Ordinal);

    [Theory]
    [InlineData("cls")]
    [InlineData("data")]
    [InlineData("packet")]
    [InlineData("r")]
    [InlineData("v")]
    public void TypesWithTheNameOfAVariable_AreRefused(string name) => Assert.StartsWith(
        name + ": the generated code",
        Assert.Throws<InvalidContractException>(() => this.Generate(Packets.Create("Probe", 1, ("Kind", Packets.Enumeration(name, "A"))))).Problems[0],
        StringComparison.Ordinal);

    [Theory]
    [InlineData("A \"quoted\"", "    \"\"\"A \"quoted\\\"\"\"\"\n")]
    [InlineData("\"\"\"\"", "    \"\"\"\\\"\\\"\\\"\\\"\"\"\"\n")]
    [InlineData("C:\\new\\", "    \"\"\"C:\\\\new\\\\\"\"\"\n")]
    public void Documentation_IsEscaped(string summary, string expected)
    {
        PacketSchema packet = new("Probe", 1, [WireField.Header, new WireField("Id", Packets.Int32) { Summary = summary }]);

        Assert.Contains("    id: int = 0\n" + expected, this.Generate(packet), StringComparison.Ordinal);
    }

    private string Generate(params PacketSchema[] packets) => Packets.Generate(_generator, "src/packets.py", packets);
}
