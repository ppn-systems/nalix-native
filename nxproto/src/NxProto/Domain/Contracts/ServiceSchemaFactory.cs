// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Schemas;

namespace NxProto.Domain.Contracts;

/// <summary>
/// Turns the services of C# contracts into schemas, with the rules of the C# generator for RPC clients.
/// </summary>
internal static class ServiceSchemaFactory
{
    private const string Rpc = "Nalix.SDK.Transport.Rpc.";
    private const string Tasks = "System.Threading.Tasks.";

    /// <summary>Returns the schema of every service without a problem.</summary>
    /// <param name="services">The services.</param>
    /// <param name="packets">All packets of the contracts, by their name with namespace; null for one that has a problem.</param>
    /// <param name="problems">Where to add what is wrong.</param>
    public static List<ServiceSchema> Create(
        IEnumerable<ServiceContract> services, IReadOnlyDictionary<string, PacketSchema?> packets, List<string> problems)
    {
        List<ServiceSchema> schemas = [];
        foreach (ServiceContract service in services)
        {
            if (service.IsGeneric)
            {
                problems.Add($"{service.FullName}: a service cannot be generic, but it can extend an interface such as IService<Ping>");
                continue;
            }
            int known = problems.Count;
            ServiceCall?[] calls = [.. service.Methods.Select(m => CreateCall(m, $"{service.FullName}.{m.Name}", packets, problems))];
            if (problems.Count == known)
            {
                schemas.Add(new ServiceSchema(TypeNames.Service(service.Name), [.. calls.OfType<ServiceCall>()]) { Summary = service.Summary });
            }
        }
        return schemas;
    }

    private static ServiceCall? CreateCall(
        ServiceMethod method, string name, IReadOnlyDictionary<string, PacketSchema?> packets, List<string> problems)
    {
        if (method.IsGeneric)
        {
            problems.Add($"{name}: a method cannot be generic");
            return null;
        }
        if (KindOf(method.Returns) is not var (hasReply, isStream))
        {
            problems.Add($"{name}: returns '{method.Returns}' instead of Task, ValueTask, RpcCall or RpcStream");
            return null;
        }
        if (method.Parameters.Count == 0)
        {
            problems.Add($"{name}: the first parameter has to be the packet to send");
            return null;
        }
        if (method.Parameters.Skip(1).FirstOrDefault(p => !IsOption(p)) is { } other)
        {
            problems.Add($"{name}: nothing carries a parameter of type '{other}' to the host. Make it a member of the packet");
            return null;
        }

        PacketSchema? request = Find(method.Parameters[0]);
        PacketSchema? reply = hasReply ? Find(method.Returns.Arguments[0]) : null;
        if (reply is { Opcode: 0 })
        {
            problems.Add($"{name}: '{reply.Name}' has no opcode, by which a reply is recognized");
        }
        if (isStream && reply is { EndsStream: false })
        {
            problems.Add($"{name}: '{reply.Name}' has no serialized member 'bool IsEndOfStream', so the stream would not end");
        }
        return request is null ? null : new ServiceCall(TypeNames.Call(method.Name), request, reply, isStream) { Summary = method.Summary };

        PacketSchema? Find(ContractType type)
        {
            if (!packets.TryGetValue(type.ToString(), out PacketSchema? packet))
            {
                problems.Add($"{name}: '{type}' is not among the packets of these contracts");
            }
            return packet;
        }
    }

    private static (bool HasReply, bool IsStream)? KindOf(ContractType returns) => (returns.FullName, returns.Arguments.Count) switch
    {
        (Tasks + "Task" or Tasks + "ValueTask", 0) => (false, false),
        (Tasks + "Task" or Tasks + "ValueTask" or Rpc + "RpcCall", 1) => (true, false),
        (Rpc + "RpcStream", 1) => (true, true),
        _ => null
    };

    // What says how to make the call. Every client has its own options for that.
    private static bool IsOption(ContractType parameter) => parameter.ToString() is
            "System.Threading.CancellationToken" or "Nalix.SDK.Options.RequestOptions" or "System.Nullable<System.Boolean>"
        || (parameter.FullName == "System.Func" && parameter.Arguments is [_, { FullName: "System.Boolean" }]);
}
