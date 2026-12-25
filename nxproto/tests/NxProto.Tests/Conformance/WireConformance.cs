// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Diagnostics;
using System.Diagnostics.CodeAnalysis;
using NxProto.CommandLine;
using NxProto.Domain.Contracts;
using NxProto.Domain.Schemas;
using NxProto.Infrastructure.Contracts;
using NxProto.Tests.Contracts;
using NxProto.Tests.Infrastructure;
using Xunit;

namespace NxProto.Tests.Conformance;

/// <summary>
/// Compares generated code with Nalix itself, on every packet of the test contracts with random content. A program in each
/// language decodes what Nalix wrote, prints every value and encodes it again; both have to match. It then reads packets
/// with a byte too many, about which it has to agree with Nalix, and damaged ones, where nothing may break and nothing may
/// be refused that Nalix could have written.
/// Needs gcc, rustc and Node.js 22.18 or later.
/// </summary>
[SuppressMessage("Security", "CA5394", Justification = "Test data has to be repeatable, not secret.")]
public abstract class WireConformance : IDisposable
{
    private const int PacketsPerType = 150;
    private const int DamagedPerPacket = 10;

    private readonly string _directory = Directory.CreateTempSubdirectory("nxproto_").FullName;

    /// <summary>Folder with nalix.h.</summary>
    protected static string ClientHeaders { get; } =
        Path.GetFullPath(Path.Combine(ProjectContractReaderTests.ContractsProject(), "../../../../clients/native/include"));

    /// <summary>Folder for the generated code.</summary>
    protected string Folder => _directory;

    /// <inheritdoc/>
    public void Dispose()
    {
        this.Dispose(isDisposing: true);
        GC.SuppressFinalize(this);
    }

    /// <summary>Removes the generated code.</summary>
    protected virtual void Dispose(bool isDisposing) => Directory.Delete(_directory, recursive: true);

    private protected static PacketSchema[] SchemasOf(List<PacketType> types) => [.. types.Select(t => t.Schema)];

    private protected async Task<List<PacketType>> GenerateAsync(string language)
    {
        string project = ProjectContractReaderTests.ContractsProject();
        using StringWriter errors = new();
        _ = await Program.RunAsync([project, "--" + language, _directory], TextWriter.Null, errors).ConfigureAwait(false);
        Assert.Equal("", errors.ToString());

        IReadOnlyList<PacketContract> contracts = (await new ProjectContractReader().ReadAsync(project).ConfigureAwait(false)).Packets;
        return [.. PacketSchemaFactory.Create(contracts)
            .Select(schema => new PacketType(typeof(AllTypes).Assembly.GetType($"NxProto.Tests.Contracts.{schema.Name}", throwOnError: true)!, schema))];
    }

    /// <param name="types">The packets to try.</param>
    /// <param name="hasNull">Whether the language tells null from empty; otherwise it writes empty.</param>
    /// <param name="program">The driver.</param>
    /// <param name="arguments">Its arguments.</param>
    private protected async Task CheckAsync(List<PacketType> types, bool hasNull, string program, params string[] arguments)
    {
        CanonicalText text = new(hasNull);
        CanonicalText withoutNull = new(hasNull: false);
        RandomValues random = new(seed: 20260701);
        Random damage = new(20260702);
        List<string> input = [];
        List<Action<Queue<string>>> checks = [];

        foreach (PacketType type in types)
        {
            for (int i = 0; i < PacketsPerType; i++)
            {
                object packet = type.Create(random);
                byte[] data = type.Serialize(packet);
                string expected = text.Of(packet, type.Schema.Fields);
                string expectedByNalix = withoutNull.Of(packet, type.Schema.Fields);
                input.Add($"s {type.Schema.Name} {Convert.ToHexString(data)}");
                checks.Add(output =>
                {
                    Assert.Equal(expected, output.Dequeue());
                    string written = output.Dequeue();
                    if (hasNull)
                    {
                        AssertSameBytes(data, Convert.FromHexString(written), bytes => type.TryDeserialize(bytes, out object? read)
                            && withoutNull.Of(read, type.Schema.Fields) == expectedByNalix);
                    }

                    // Nalix finds the same values in what the generated code wrote. It reads some collections that are null as empty.
                    Assert.True(type.TryDeserialize(Convert.FromHexString(written), out object? again), $"Nalix refuses {written}");
                    Assert.Equal(expectedByNalix, withoutNull.Of(again, type.Schema.Fields));
                });

                byte[] longer = [.. data, 0];
                string verdict = type.TryDeserialize(longer, out _) ? "ok" : "bad";
                input.Add($"t {type.Schema.Name} {Convert.ToHexString(longer)}");
                checks.Add(output => Assert.Equal(verdict, output.Dequeue()));

                for (int j = 0; j < DamagedPerPacket; j++)
                {
                    byte[] damaged = Damage(data, damage);
                    bool isGenuine = type.TryDeserialize(damaged, out object? other) && type.Serialize(other).AsSpan().SequenceEqual(damaged);
                    input.Add($"t {type.Schema.Name} {Convert.ToHexString(damaged)}");
                    checks.Add(output => Assert.False(
                        output.Dequeue() == "bad" && isGenuine, $"Only Nalix accepts {type.Schema.Name} {Convert.ToHexString(damaged)}"));
                }
            }
        }

        Queue<string> output = new((await RunAsync(program, arguments, string.Join('\n', input) + "\n").ConfigureAwait(false)).Split('\n'));
        foreach (Action<Queue<string>> check in checks)
        {
            check(output);
        }
    }

    /// <summary>
    /// Compares what Nalix and the generated code wrote. Nalix copies some structs from memory together with the gaps between
    /// their fields, which can hold anything. Only there, where a byte alone changes nothing for Nalix, may they differ.
    /// </summary>
    private static void AssertSameBytes(byte[] expected, byte[] written, Predicate<byte[]> isSameValue)
    {
        Assert.Equal(expected.Length, written.Length);
        for (int i = 0; i < expected.Length; i++)
        {
            if (expected[i] != written[i])
            {
                byte[] changed = [.. expected];
                changed[i] = written[i];
                Assert.True(written[i] == 0 && isSameValue(changed), $"Byte {i} differs: {Convert.ToHexString(expected)} {Convert.ToHexString(written)}");
            }
        }
    }

    private static byte[] Damage(byte[] data, Random random)
    {
        byte[] damaged = [.. data];
        int position = random.Next(6, data.Length);
        damaged[position] = random.Next(4) switch
        {
            0 => 0,
            1 => 0x7F,
            2 => 0xFF,
            _ => (byte)(damaged[position] + 1)
        };
        return damaged;
    }

    /// <summary>Checks the types of generated Python code where mypy is installed.</summary>
    private protected async Task CheckPythonTypesAsync(params string[] files)
    {
        string[] folders = (Environment.GetEnvironmentVariable("PATH") ?? "").Split(Path.PathSeparator);
        if (Array.Exists(folders, folder => File.Exists(Path.Combine(folder, "mypy"))))
        {
            _ = await RunAsync("mypy", ["--strict", "--python-version", "3.10", .. files]).ConfigureAwait(false);
        }
    }

    private protected async Task<string> RunAsync(string program, IReadOnlyList<string> arguments, string input = "")
    {
        ProcessStartInfo start = new(program, arguments)
        {
            WorkingDirectory = _directory,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true
        };
        using Process process = Process.Start(start)!;
        Task<string> output = process.StandardOutput.ReadToEndAsync();
        Task<string> error = process.StandardError.ReadToEndAsync();
        await process.StandardInput.WriteAsync(input).ConfigureAwait(false);
        process.StandardInput.Close();
        await process.WaitForExitAsync().ConfigureAwait(false);
        Assert.True(process.ExitCode == 0, $"{program} failed with {process.ExitCode}:\n{await error.ConfigureAwait(false)}{await output.ConfigureAwait(false)}");
        return await output.ConfigureAwait(false);
    }
}
