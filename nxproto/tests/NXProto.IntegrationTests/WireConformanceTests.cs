// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Diagnostics;
using System.Globalization;
using NXProto.Cli;
using NXProto.TestContracts;
using Xunit;

namespace NXProto.IntegrationTests;

/// <summary>
/// Generates code for <see cref="AllTypes"/>, compiles it and compares it with Nalix itself: each driver decodes a packet
/// that Nalix wrote, prints some of its values, encodes it again and then decodes damaged copies of it.
/// Needs gcc, rustc and Node.js 22.18 or later.
/// </summary>
public sealed class WireConformanceTests : IDisposable
{
    private static readonly string s_drivers = Path.Combine(AppContext.BaseDirectory, "Drivers");

    private readonly string _directory = Directory.CreateTempSubdirectory("nxproto_").FullName;

    public void Dispose() => Directory.Delete(_directory, recursive: true);

    [Fact]
    public async Task C_AgreesWithNalix()
    {
        await GenerateAsync("c");
        string program = Path.Combine(_directory, "driver");
        string[] options = ["-std=c99", "-Wall", "-Wextra", "-Werror", "-g", "-fsanitize=address,undefined", "-fno-sanitize-recover=all", "-Iinclude"];
        _ = await RunAsync("gcc", [.. options, "src/packets.c", Path.Combine(s_drivers, "driver.c"), "-o", program]);
        _ = await RunAsync("gcc", [.. options, "src/packets.c", "tests/packet_test.c", "-o", "packet_test"]);

        _ = await RunAsync(Path.Combine(_directory, "packet_test"), []);
        await CheckAsync(nullsSurvive: true, program);
    }

    [Fact]
    public async Task Rust_AgreesWithNalix()
    {
        await GenerateAsync("rust");
        File.Copy(Path.Combine(s_drivers, "driver.rs"), Path.Combine(_directory, "src", "main.rs"));
        string program = Path.Combine(_directory, "driver");
        _ = await RunAsync("rustc", ["--edition=2021", "-Dwarnings", "src/main.rs", "-o", program]);
        _ = await RunAsync("rustc", ["--edition=2021", "-Dwarnings", "--test", "src/main.rs", "-o", "tests"]);

        _ = await RunAsync(Path.Combine(_directory, "tests"), []);
        await CheckAsync(nullsSurvive: false, program);
    }

    [Fact]
    public async Task TypeScript_AgreesWithNalix()
    {
        await GenerateAsync("typescript");
        string driver = Path.Combine(_directory, "src", "driver.ts");
        File.Copy(Path.Combine(s_drivers, "driver.ts"), driver);

        await CheckAsync(nullsSurvive: false, "node", "--no-warnings", driver);
    }

    private async Task GenerateAsync(string language) => Assert.Equal(0, await GenerationRunner.RunAsync(new CliOptions
    {
        AssemblyPath = typeof(AllTypes).Assembly.Location,
        Targets = [new GenerationTarget(language, _directory)]
    }).ConfigureAwait(false));

    /// <param name="nullsSurvive">Whether the language tells null from empty; otherwise it writes empty.</param>
    private async Task CheckAsync(bool nullsSurvive, string program, params string[] arguments)
    {
        using AllTypes sample = AllTypes.Sample();
        Assert.Equal(Expect(sample, sample), await RunAsync(program, [.. arguments, Convert.ToHexString(sample.Serialize())]).ConfigureAwait(false));

        using AllTypes empty = new();
        using AllTypes nulls = new() { Text = null!, Raw = null!, Numbers = null!, Words = null! };
        Assert.Equal(
            Expect(nulls, nullsSurvive ? nulls : empty),
            await RunAsync(program, [.. arguments, Convert.ToHexString(nulls.Serialize())]).ConfigureAwait(false));
    }

    private static string Expect(AllTypes packet, AllTypes written) => string.Create(CultureInfo.InvariantCulture, $"""
        i32={packet.I32}
        u64={packet.U64}
        f32={packet.F32}
        f64={packet.F64}
        text={packet.Text}
        maybe={packet.Maybe?.ToString(CultureInfo.InvariantCulture) ?? "null"}
        maybe_not={packet.MaybeNot?.ToString(CultureInfo.InvariantCulture) ?? "null"}
        numbers={string.Join(',', packet.Numbers ?? [])}
        words={string.Join(',', packet.Words ?? [])}
        last={packet.Last}
        {Convert.ToHexString(written.Serialize())}

        """).ReplaceLineEndings("\n");

    private async Task<string> RunAsync(string program, IReadOnlyList<string> arguments)
    {
        ProcessStartInfo start = new(program, arguments)
        {
            WorkingDirectory = _directory,
            RedirectStandardOutput = true,
            RedirectStandardError = true
        };
        using Process process = Process.Start(start)!;
        Task<string> error = process.StandardError.ReadToEndAsync();
        string output = await process.StandardOutput.ReadToEndAsync().ConfigureAwait(false);
        await process.WaitForExitAsync().ConfigureAwait(false);
        Assert.True(process.ExitCode == 0, $"{program} failed with {process.ExitCode}:\n{output}\n{await error.ConfigureAwait(false)}");
        return output;
    }
}
