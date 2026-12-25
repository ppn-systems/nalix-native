// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Nalix.Abstractions.Networking.Rpc;
using Nalix.InteropHost.Packets;
using Nalix.SDK.Options;
using Nalix.SDK.Transport.Rpc;

namespace Nalix.InteropHost.Services;

/// <summary>What the handlers of this host answer.</summary>
[RpcService]
public interface IInterop
{
    /// <summary>Returns the same bytes.</summary>
    ValueTask<EchoPacket> EchoAsync(EchoPacket packet, RequestOptions? options = null, CancellationToken cancellationToken = default);

    /// <summary>Counts from 0 up to the number asked for.</summary>
    RpcStream<CountPacket> CountAsync(CountPacket packet, CancellationToken cancellationToken = default);

    /// <summary>Sends bytes and waits for nothing. They come back all the same.</summary>
    ValueTask PostAsync(EchoPacket packet, bool? encrypt = null, CancellationToken cancellationToken = default);
}
