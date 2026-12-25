// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Chat.Contracts.Packets;
using Nalix.Abstractions.Networking.Rpc;
using Nalix.SDK.Transport.Rpc;

namespace Chat.Contracts.Services;

/// <summary>What a client can ask of the chat.</summary>
[RpcService]
public interface IChat
{
    /// <summary>Signs a user in.</summary>
    ValueTask<LoginReply> LoginAsync(LoginRequest request, CancellationToken cancellationToken = default);

    /// <summary>Returns older messages, the newest first.</summary>
    RpcStream<HistoryItem> HistoryAsync(HistoryQuery query, CancellationToken cancellationToken = default);

    /// <summary>Shows a message to everyone.</summary>
    ValueTask PostAsync(ChatMessage message, CancellationToken cancellationToken = default);
}
