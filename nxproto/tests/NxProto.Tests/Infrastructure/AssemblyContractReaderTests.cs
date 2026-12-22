// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Contracts;
using NxProto.Infrastructure.Contracts;
using NxProto.Tests.Contracts;
using Xunit;

namespace NxProto.Tests.Infrastructure;

public sealed class AssemblyContractReaderTests
{
    [Theory]
    [InlineData(typeof(PropertyOpcode), 0x0501)]
    [InlineData(typeof(ConstantOpcode), 0x0502)]
    [InlineData(typeof(BothOpcodes), 0x0503)]
    [InlineData(typeof(NoOpcode), 0)]
    public void Opcode_IsThatOfAStaticMember(Type type, int expected) => Assert.Equal(expected, AssemblyContractReader.Read(type).Opcode);

    [Fact]
    public async Task Assembly_IsReadWithItsMembers()
    {
        IReadOnlyList<PacketContract> contracts = await new AssemblyContractReader().ReadAsync(typeof(AllTypes).Assembly.Location);

        PacketContract contract = Assert.Single(contracts);
        Assert.Equal(nameof(AllTypes), contract.Name);
        Assert.Equal(AllTypes.StaticOpCode, contract.Opcode);
        Assert.Contains(new ContractMember("Shade", new ContractType("System.UInt16"), 22, false), contract.Members);
    }

    private sealed class PropertyOpcode
    {
        public static ushort StaticOpCode => 0x0501;
    }

    private sealed class ConstantOpcode
    {
        public const ushort OpCode = 0x0502;
    }

    private sealed class BothOpcodes
    {
        public const ushort OpCode = 1;

        public static ushort StaticOpCode => 0x0503;
    }

    private sealed class NoOpcode
    {
        public int Value { get; set; }
    }
}
