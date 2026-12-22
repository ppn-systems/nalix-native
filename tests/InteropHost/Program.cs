// A real Nalix host the client tests run against. Usage: InteropHost [tcpPort] [webSocketPort]
// Prints READY once it listens and stops when its standard input closes.
using InteropHost;
using Microsoft.Extensions.Logging;
using Nalix.Hosting;
using Nalix.Hosting.Protocols;

ushort tcpPort = args.Length > 0 ? ushort.Parse(args[0]) : (ushort)27310;
ushort webSocketPort = args.Length > 1 ? ushort.Parse(args[1]) : (ushort)27312;

using ILoggerFactory loggerFactory = LoggerFactory.Create(static builder => builder
    .SetMinimumLevel(Environment.GetEnvironmentVariable("INTEROP_LOG") is { } level ? Enum.Parse<LogLevel>(level) : LogLevel.Warning)
    .AddConsole(static options => options.LogToStandardErrorThreshold = LogLevel.Trace));

await using NetworkApplication app = NetworkApplication.CreateBuilder()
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

using CancellationTokenSource stop = new();
_ = Task.Run(() =>
{
    while (Console.In.ReadLine() is not null) { }
    stop.Cancel();
});

Task running = app.RunAsync(stop.Token);
if (await Task.WhenAny(running, Task.Delay(500)) != running)
{
    Console.WriteLine("READY");
}
await running;
