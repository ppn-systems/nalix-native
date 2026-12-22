// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

// A real Nalix host the client tests run against. Usage: Nalix.InteropHost [tcpPort] [webSocketPort]
//    or: Nalix.InteropHost vectors <directory>, which writes the files in tests/vectors.
// Prints READY once it listens and stops when its standard input closes.
using System.Globalization;
using System.Runtime.CompilerServices;
using Microsoft.Extensions.Logging;
using Nalix.Hosting;
using Nalix.Hosting.Protocols;
using Nalix.InteropHost.Handlers;
using Nalix.InteropHost.Vectors;

if (args is ["vectors", string directory])
{
    new VectorWriter().Write(directory);
    return;
}

ushort tcpPort = args.Length > 0 ? ushort.Parse(args[0], CultureInfo.InvariantCulture) : (ushort)27310;
ushort webSocketPort = args.Length > 1 ? ushort.Parse(args[1], CultureInfo.InvariantCulture) : (ushort)27312;

using ILoggerFactory loggerFactory = LoggerFactory.Create(static builder => builder
    .SetMinimumLevel(Environment.GetEnvironmentVariable("INTEROP_LOG") is { } level ? Enum.Parse<LogLevel>(level) : LogLevel.Warning)
    .AddConsole(static options => options.LogToStandardErrorThreshold = LogLevel.Trace));

NetworkApplication app = NetworkApplication.CreateBuilder()
    .UseLogger(loggerFactory.CreateLogger("Interop"))
    .UseSecureConnections()
    .UseSystemControl()
    .UseTimeSync()
    .UseSessions()
    .MapHandlers(typeof(EchoHandlers))
    .MapHandlers(typeof(CountHandlers))
    .MapTcp<DefaultProtocol>().OnPort(tcpPort).Bind()
    .MapWebSocket<DefaultProtocol>().OnPort(webSocketPort).WithPath("/ws").Bind()
    .Build();
await using ConfiguredAsyncDisposable disposal = app.ConfigureAwait(false);

using CancellationTokenSource stop = new();
_ = Task.Run(() =>
{
    while (Console.In.ReadLine() is not null) { }
    stop.Cancel();
});

Task running = app.RunAsync(stop.Token);
if (await Task.WhenAny(running, Task.Delay(500)).ConfigureAwait(false) != running)
{
    Console.WriteLine("READY");
}
await running.ConfigureAwait(false);
