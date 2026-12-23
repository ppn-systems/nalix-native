// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain;
using NxProto.Domain.Contracts;
using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;
using Xunit;

namespace NxProto.Tests.Domain;

public sealed class PacketSchemaFactoryTests
{
    private static readonly ContractType s_int = new("System.Int32");

    [Fact]
    public void Fields_AreOrderedAndNamed()
    {
        PacketSchema packet = Assert.Single(PacketSchemaFactory.Create([Contract("Chat",
            new("Text", new ContractType("System.String"), 1, false),
            new("_room", new ContractType("System.Nullable", new ContractType("System.Int64")), 0, false),
            new("Id", s_int, 0, true))]));

        Assert.Equal(["Header", "Id", "Room", "Text"], packet.Fields.Select(f => f.Name));
        Assert.Equal([false, false, true, false], packet.Fields.Select(f => f.Type is WireType.Nullable));
    }

    [Fact]
    public void EveryProblem_IsReportedAtOnce()
    {
        InvalidContractException error = Assert.Throws<InvalidContractException>(() => PacketSchemaFactory.Create(
        [
            Contract("Fine", new ContractMember("A", s_int, 0, false)),
            Contract("Bad",
                new("Thing", new ContractType("System.Object"), 0, false),
                new("B", s_int, 1, false),
                new("C", s_int, 1, false)),
            Contract("Twice", new("_value", s_int, 0, false), new("Value", s_int, 1, false)),
            Contract("Titled", new ContractMember("Header", s_int, 0, false))
        ]));

        Assert.Equal(
        [
            "App.Bad: 'B' and 'C' share order 1",
            "App.Bad.Thing: type 'System.Object' has no wire format",
            "App.Twice: several members are named 'Value'",
            "App.Titled: several members are named 'Header'"
        ], error.Problems);
        Assert.All(error.Problems, p => Assert.Contains(p, error.Message, StringComparison.Ordinal));
    }

    private static PacketContract Contract(string name, params ContractMember[] members) => new(name, "App." + name, 1, members);
}
