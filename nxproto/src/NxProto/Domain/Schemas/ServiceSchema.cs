// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Domain.Schemas;

/// <summary>
/// A group of calls to a host: which packet to send, and which one answers.
/// </summary>
/// <param name="Name">Name in Pascal case, without the <c>I</c> of the interface.</param>
/// <param name="Calls">Its calls.</param>
public sealed record ServiceSchema(string Name, IReadOnlyList<ServiceCall> Calls)
{
    /// <summary>What the contract says about the service, in one line; empty when it says nothing.</summary>
    public string Summary { get; init; } = "";

    /// <summary>Name of the class that makes the calls.</summary>
    public string ClientName => this.Name + "Client";
}

/// <summary>
/// One call of a <see cref="ServiceSchema"/>.
/// </summary>
/// <param name="Name">Name in Pascal case, without <c>Async</c>.</param>
/// <param name="Request">The packet to send.</param>
/// <param name="Reply">The packet that answers, or null when none does.</param>
/// <param name="IsStream">Whether many packets answer, up to one that marks the end.</param>
public sealed record ServiceCall(string Name, PacketSchema Request, PacketSchema? Reply, bool IsStream)
{
    /// <summary>What the contract says about the call, in one line; empty when it says nothing.</summary>
    public string Summary { get; init; } = "";
}
