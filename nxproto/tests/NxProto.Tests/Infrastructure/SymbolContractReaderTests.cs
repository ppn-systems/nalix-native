// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Microsoft.CodeAnalysis;
using NxProto.Domain.Contracts;
using Xunit;

namespace NxProto.Tests.Infrastructure;

/// <summary>
/// Which members of a packet Nalix serializes and in what order. Every case is read from source and from an assembly.
/// </summary>
public sealed class SymbolContractReaderTests
{
    [Fact]
    public void Documentation_IsReadAsPlainText()
    {
        PacketContract packet = Assert.Single(Source.ReadProject("""
            /// <summary>
            /// First line, <c>code</c> &amp; <see cref="B.Text"/>.
            /// <para>Next <paramref name="x"/> <see langword="null"/>.</para>
            /// </summary>
            [Packet] public sealed class A
            {
                /// <summary>The <see cref="List{T}"/> of it.</summary>
                [SerializeOrder(0)] public Color Value;
                /// <inheritdoc/>
                [SerializeOrder(1)] public int Nothing;
                /// <summary>Broken <b></summary>
                [SerializeOrder(2)] public int Broken;
            }
            public class B { public int Text; }
            /// <summary>Colors.</summary>
            public enum Color { /// <summary>Like blood.</summary>
                Red }
            """));

        Assert.Equal("First line, code & Text. Next x null.", packet.Summary);
        Assert.Equal(["The List of it.", "", ""], packet.Members.Select(m => m.Summary));
        Assert.Equal("Colors.", packet.Members[0].Type.Summary);
        Assert.Equal("Like blood.", packet.Members[0].Type.Enumeration!.Values[0].Summary);
    }

    [Theory]
    [InlineData("[SerializeOrder(1)] public int A; [SerializeOrder(0)] public int B;", "B A")]
    [InlineData("[SerializeOrder(5)] public int A; [SerializeHeader(9)] public int B; [SerializeHeader(1)] public int C;", "C B A")]
    [InlineData("public int A; [SerializeOrder(9)] public int B; public int C;", "B A C")]
    [InlineData("public int A { get; set; } internal int B { get; set; } private int C { get; set; } protected int D { get; set; }", "A B")]
    [InlineData("[SerializeOrder(0)] private int _a; [SerializeOrder(1)] protected int B { get; set; }", "_a B")]
    [InlineData("[SerializeDynamicSize(9)] private string A { get; set; }", "A")]
    [InlineData("public static int A; public const int B = 1; public int C;", "C")]
    [InlineData("public int this[int i] => i; public int A { get; set; }", "A")]
    public void Members_AreThoseThatAreVisibleOrMarked(string members, string expected) => Assert.Equal(expected, NamesOf(members));

    [Theory]
    [InlineData("[SerializeIgnore] public int A; public int B;", "B")]
    [InlineData("[SerializeIgnore, SerializeOrder(0)] public int A;", "A")]
    [InlineData("[field: SerializeIgnore] public int A { get; set; }", "")]
    public void IgnoredMembers_AreLeftOutUnlessMarked(string members, string expected) => Assert.Equal(expected, NamesOf(members));

    [Theory]
    [InlineData("[SerializeOrder(1)] private int _value; public int Value { get => _value; set => _value = value; } [SerializeOrder(0)] public int B { get; set; }", "B Value")]
    [InlineData("[SerializeOrder(1)] private int _Value; public int Value { get => _Value; set => _Value = value; } [SerializeOrder(2)] public int B { get; set; }", "Value B")]
    [InlineData("[field: SerializeOrder(3)] public int A { get; set; } [SerializeOrder(2)] public int B { get; set; }", "B A")]
    public void WrappedFields_GiveTheirOrderToTheProperty(string members, string expected) => Assert.Equal(expected, NamesOf(members));

    [Fact]
    public void BaseClasses_ComeFirst() => Assert.Equal("H X Y Z", string.Join(' ', Assert.Single(Source.Read("""
        public abstract class Top { public int X { get; set; } [SerializeHeader(0)] public int H { get; set; } }
        public abstract class Middle : Top { public int Y { get; set; } }
        [Packet] public sealed class A : Middle { public int Z { get; set; } }
        """)).Members.Select(m => m.Name)));

    [Fact]
    public void Overrides_CountOnceAndInheritTheOrder()
    {
        PacketContract packet = Assert.Single(Source.Read("""
            public abstract class Base { [SerializeOrder(4)] public virtual int V { get; set; } [SerializeOrder(2)] public int A { get; set; } }
            [Packet] public sealed class P : Base { public override int V { get; set; } [SerializeOrder(3)] public int B { get; set; } }
            """));

        Assert.Equal([("A", 2), ("B", 3), ("V", 4)], packet.Members.Select(m => (m.Name, m.Order)));
    }

    [Fact]
    public void FieldsAndPropertiesWithoutOrder_NeedTheSource()
    {
        const string Mixed = "[Packet] public class A { public int X { get; set; } public int Y; }";

        Assert.Equal(["X", "Y"], Assert.Single(Source.ReadProject(Mixed)).Members.Select(m => m.Name));
        InvalidOperationException error = Assert.Throws<InvalidOperationException>(() => Source.ReadAssembly(Mixed));
        Assert.Contains("read the project instead", error.Message, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData("public const ushort OpCode = 0x10;", 0x10)]
    [InlineData("public static ushort StaticOpCode => 0x11;", 0x11)]
    [InlineData("public static ushort StaticOpCode { get; } = 0x7012;", 0x7012)]
    [InlineData("public static ushort StaticOpCode { get { return 0xF013; } }", 0xF013)]
    [InlineData("public static readonly ushort OPCODE = 0xFFFF;", 0xFFFF)]
    [InlineData("public static ushort OpCode => Value; private const ushort Value = 0x300;", 0x300)]
    [InlineData("public static int Other = 3; public static int StaticOpCode { get; } = 1;", 1)]
    [InlineData("public const ushort OPCODE = 1; public static ushort StaticOpCode => 0x14;", 0x14)]
    [InlineData("public int OpCode() => 5;", 0)]
    [InlineData("", 0)]
    public void Opcode_IsThatOfAStaticMember(string member, int expected)
    {
        string source = $"[Packet] public sealed class A {{ {member} }}";

        Assert.Equal(expected, Assert.Single(Source.Read(source)).Opcode);
        Assert.Equal(expected, Assert.Single(Source.Read(source, OptimizationLevel.Debug)).Opcode);
    }

    [Theory]
    [InlineData("[Packet] public class A : IPacketStaticOpcode { static ushort IPacketStaticOpcode.StaticOpCode => 0x1003; }")]
    [InlineData("[Packet] public class A : IPacketStaticOpcode { static ushort IPacketStaticOpcode.StaticOpCode { get; } = 0x1003; }")]
    [InlineData("[Packet] public class A : IPacketStaticOpcode { static ushort IPacketStaticOpcode.StaticOpCode => 0x1003; public static ushort StaticOpCode => 1; }")]
    [InlineData("[Packet, PacketOpcode(7)] public class A : IPacketStaticOpcode { public static ushort StaticOpCode => 0x1003; }")]
    [InlineData("public class B : IPacketStaticOpcode { public static ushort StaticOpCode => 0x1003; } [Packet] public class A : B { public const ushort OpCode = 1; }")]
    [InlineData("public class B<T> : IPacketStaticOpcode { static ushort IPacketStaticOpcode.StaticOpCode { get; } = 0x1003; } [Packet] public class A : B<int>;")]
    public void Opcode_IsWhatImplementsTheInterface(string source)
    {
        Assert.Equal(0x1003, Assert.Single(Source.Read(source)).Opcode);
        Assert.Equal(0x1003, Assert.Single(Source.Read(source, OptimizationLevel.Debug)).Opcode);
    }

    [Fact]
    public void Opcode_InAnAttribute_ComesFirst()
        => Assert.Equal(7, Assert.Single(Source.Read("[Packet, PacketOpcode(7)] public class A { public const ushort OpCode = 8; }")).Opcode);

    [Theory]
    [InlineData("public static ushort StaticOpCode => (ushort)Environment.ProcessorCount;")]
    [InlineData("public const int OpCode = 0x10000;")]
    [InlineData("public const int OpCode = -1;")]
    public void Opcode_ThatIsNoConstant_IsRefused(string member)
    {
        string source = $"[Packet] public class A {{ {member} }}";

        _ = Assert.Throws<InvalidOperationException>(() => Source.ReadProject(source));
        _ = Assert.Throws<InvalidOperationException>(() => Source.ReadAssembly(source));
    }

    [Fact]
    public void Packets_AreTheConcreteClassesWithTheAttribute() => Assert.Equal(["B", "Outer.C"], Source.Read("""
        [Packet] public abstract class A;
        [Packet] public class B;
        public class Outer { [Packet] public class C; }
        [Packet] public class D<T>;
        public class E;
        """).Select(p => p.FullName));

    [Fact]
    public void PartialClasses_AreReadOnce()
        => Assert.Single(Source.Read("[Packet] public partial class A; public partial class A { [SerializeOrder(0)] public int X; }"));

    private static string NamesOf(string members)
        => string.Join(' ', Assert.Single(Source.Read($"[Packet] public class Probe {{ {members} }}")).Members.Select(m => m.Name));
}
