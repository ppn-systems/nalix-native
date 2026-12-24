// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;
using NxProto.Domain;
using NxProto.Domain.Contracts;
using NxProto.Domain.Schemas;
using NxProto.Tests.Infrastructure;
using Xunit;

namespace NxProto.Tests.Domain;

/// <summary>
/// What the methods of an interface become. Every case is read from source and from an assembly.
/// </summary>
public sealed class ServiceSchemaFactoryTests
{
    private const string Packets = """
        namespace App
        {
            [Packet] public class Ask { public const ushort OpCode = 1; }
            [Packet] public class Answer { public const ushort OpCode = 2; }
            [Packet] public class Item { public const ushort OpCode = 3; public bool IsEndOfStream { get; set; } }
            [Packet] public class Free;
            public class Other;
            [Packet] public abstract class Base;
        }

        """;

    [Theory]
    [InlineData("Task CallAsync(Ask a);", "Call Ask -> ")]
    [InlineData("ValueTask Call(Ask a, bool? encrypt = null, CancellationToken ct = default);", "Call Ask -> ")]
    [InlineData("Task Call(Free a);", "Call Free -> ")]
    [InlineData("Task<Answer> CallAsync(Ask a, RequestOptions? options = null, Func<Answer, bool>? matches = null);", "Call Ask -> Answer")]
    [InlineData("ValueTask<Answer?> CallAsync(Ask a);", "Call Ask -> Answer")]
    [InlineData("RpcCall<Item> Call(Ask a);", "Call Ask -> Item")]
    [InlineData("RpcStream<Item> Call(Ask a);", "Call Ask -> Item*")]
    [InlineData("Task Async(Ask a); Task callAsync(Ask a);", "Async Ask -> |Call Ask -> ")]
    public void Methods_AreCalls(string methods, string expected) => Assert.Equal(expected, string.Join('|', Create(methods).Calls.Select(Describe)));

    [Theory]
    [InlineData("void Call(Ask a);", "returns 'System.Void' instead of Task, ValueTask, RpcCall or RpcStream")]
    [InlineData("Answer Call(Ask a);", "returns 'App.Answer' instead of Task, ValueTask, RpcCall or RpcStream")]
    [InlineData("IAsyncEnumerable<Item> Call(Ask a);", "returns 'System.Collections.Generic.IAsyncEnumerable<App.Item>' instead of Task, ValueTask, RpcCall or RpcStream")]
    [InlineData("Task Call();", "the first parameter has to be the packet to send")]
    [InlineData("Task Call(CancellationToken ct);", "'System.Threading.CancellationToken' is not among the packets of these contracts")]
    [InlineData("Task Call(Base a);", "'App.Base' is not among the packets of these contracts")]
    [InlineData("Task<Other> Call(Ask a);", "'App.Other' is not among the packets of these contracts")]
    [InlineData("Task Call(Ask a, int page);", "nothing carries a parameter of type 'System.Int32' to the host. Make it a member of the packet")]
    [InlineData("Task Call(Ask a, Func<Ask, int> f);", "nothing carries a parameter of type 'System.Func<App.Ask, System.Int32>' to the host. Make it a member of the packet")]
    [InlineData("RpcStream<Answer> Call(Ask a);", "'Answer' has no serialized member 'bool IsEndOfStream', so the stream would not end")]
    [InlineData("Task<Free> Call(Ask a);", "'Free' has no opcode, by which a reply is recognized")]
    [InlineData("Task<T> Call<T>(Ask a);", "a method cannot be generic")]
    public void MethodsWithoutAMeaning_AreRefused(string method, string problem) => Assert.Equal(["App.ICalls.Call: " + problem], Refuse(method));

    [Fact]
    public void EveryProblem_IsNamedAtOnce()
    {
        const string Source = """
            namespace App
            {
                [Packet] public class Bad { [SerializeOrder(0)] public object? Value; }
                [RpcService] public interface IOne { Task<Bad> Fine(Bad a); void Call(Bad a); }
                [RpcService] public interface ITwo<T> { Task Call(T a); }
            }
            """;

        IReadOnlyList<string> problems = RefuseSource(Source);
        Assert.Equal(3, problems.Count);
        Assert.StartsWith("App.Bad.Value: ", problems[0], StringComparison.Ordinal);
        Assert.StartsWith("App.IOne.Call: ", problems[1], StringComparison.Ordinal);
        Assert.StartsWith("App.ITwo<T>: a service cannot be generic", problems[2], StringComparison.Ordinal);
    }

    [Fact]
    public void InheritedMethods_AreCalls()
    {
        ServiceSchema service = Create("new Task Close(Ask a);", " : IBase<Answer>",
            "public interface IBase<T> { Task Close(Ask a); Task<T> Open(Ask a); static Task Help(Ask a) => Task.CompletedTask; }");

        Assert.Equal(["Close Ask -> ", "Open Ask -> Answer"], service.Calls.Select(Describe));
    }

    [Fact]
    public void MethodsInEveryPart_AreCalls_ButPropertiesAreNot()
    {
        const string Source = Packets + """
            namespace App
            {
                [RpcService] public partial interface ICalls { Task Open(Ask a); bool IsOpen { get; } }
                public partial interface ICalls { Task Close(Ask a); }
            }
            """;

        ServiceSchema service = Assert.Single(Create(NxProto.Tests.Infrastructure.Source.ReadWithServices(Source)).Services);
        Assert.Equal(["Open Ask -> ", "Close Ask -> "], service.Calls.Select(Describe));
    }

    [Theory]
    [InlineData("IChat", "Chat")]
    [InlineData("Chat", "Chat")]
    [InlineData("Item", "Item")]
    [InlineData("I", "I")]
    public void Services_LoseTheLetterOfInterfaces(string name, string expected) => Assert.Equal(
        expected, Assert.Single(PacketSchemaFactory.Create([], [new ServiceContract(name, name, [])]).Services).Name);

    [Fact]
    public void Documentation_IsKept()
    {
        ServiceSchema service = Create("/// <summary>About the <c>call</c>.</summary>\n Task Call(Ask a);");

        Assert.Equal(("About it.", "About the call."), (service.Summary, service.Calls[0].Summary));
    }

    [Theory]
    [InlineData("public interface ICalls { void Call(); }")]
    [InlineData("[RpcService] public interface ICalls;")]
    [InlineData("[RpcService] public interface ICalls { static void Help() { } }")]
    public void OnlyInterfacesWithTheAttributeAndACall_AreServices(string source) => Assert.Empty(Source.ReadWithServices(source).Services);

    [Fact]
    public void PacketsAreFound_WhereANameIsAKeyword()
    {
        const string Source = """
            namespace App.@event
            {
                public static class @lock { [Packet] public class @class { public const ushort OpCode = 1; } }
                [RpcService] public interface ICalls { Task<@lock.@class> Call(@lock.@class a); }
            }
            """;

        ServiceSchema service = Assert.Single(Create(NxProto.Tests.Infrastructure.Source.ReadWithServices(Source)).Services);
        Assert.Equal(["Call class -> class"], service.Calls.Select(Describe));
    }

    private static ServiceSchema Create(string methods, string bases = "", string others = "")
        => Assert.Single(Create(Source.ReadWithServices(Declare(methods, bases, others))).Services);

    private static (List<PacketSchema> Packets, List<ServiceSchema> Services) Create(ContractSet set)
        => PacketSchemaFactory.Create(set.Packets, set.Services);

    private static IReadOnlyList<string> Refuse(string methods) => RefuseSource(Declare(methods, "", ""));

    private static IReadOnlyList<string> RefuseSource(string source)
        => Assert.Throws<InvalidContractException>(() => Create(Source.ReadWithServices(source))).Problems;

    private static string Declare(string methods, string bases, string others) => $$"""
        {{Packets}}
        namespace App
        {
            {{others}}
            /// <summary>About it.</summary>
            [RpcService] public interface ICalls{{bases}}
            {
                {{methods}}
            }
        }
        """;

    private static string Describe(ServiceCall call) => $"{call.Name} {call.Request.Name} -> {call.Reply?.Name}{(call.IsStream ? "*" : "")}";
}
