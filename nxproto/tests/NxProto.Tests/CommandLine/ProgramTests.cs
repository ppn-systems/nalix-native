// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.CommandLine;
using NxProto.Tests.Contracts;
using Xunit;

namespace NxProto.Tests.CommandLine;

public sealed class ProgramTests : IDisposable
{
    private readonly string _directory = Directory.CreateTempSubdirectory("nxproto_").FullName;

    public void Dispose() => Directory.Delete(_directory, recursive: true);

    [Fact]
    public async Task Run_WritesFilesAndListsThem()
    {
        (int code, string output, string errors) = await RunAsync(typeof(AllTypes).Assembly.Location, "--ts", _directory);

        Assert.Equal((0, ""), (code, errors));
        Assert.Contains("Packets: 6", output, StringComparison.Ordinal);
        Assert.Contains("src/packets.ts", output, StringComparison.Ordinal);
        Assert.True(File.Exists(Path.Combine(_directory, "src", "packets.ts")));
    }

    [Theory]
    [InlineData("--help", "Usage:")]
    [InlineData("--version", "nxproto ")]
    public async Task Run_AnswersQuestions(string argument, string expected)
    {
        (int code, string output, _) = await RunAsync(argument);

        Assert.Equal(0, code);
        Assert.Contains(expected, output, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData(2, "Unknown option", "--nonsense")]
    [InlineData(1, "neither a C# project nor an assembly", "notes.txt", "--c", "out")]
    public async Task Run_ReportsErrorsApartFromOutput(int expected, string message, params string[] args)
    {
        (int code, string output, string errors) = await RunAsync(args);

        Assert.Equal((expected, ""), (code, output));
        Assert.Contains(message, errors, StringComparison.Ordinal);
    }

    [Fact]
    public async Task Run_WritesDetailsOnlyWhenAsked()
    {
        string[] args = [Path.Combine(_directory, "Missing.csproj"), "--c", _directory];

        (int code, _, string errors) = await RunAsync(args);
        (int verboseCode, _, string details) = await RunAsync([.. args, "--verbose"]);

        Assert.Equal((1, 1), (code, verboseCode));
        Assert.Equal($"error: Could not find file '{args[0]}'.{Environment.NewLine}", errors);
        Assert.Contains("   at ", details, StringComparison.Ordinal);
        Assert.Empty(Directory.GetFileSystemEntries(_directory));
    }

    [Fact]
    public async Task Run_ChecksInsteadOfWriting()
    {
        string[] args = [typeof(AllTypes).Assembly.Location, "--ts", Path.Combine(_directory, "a b")];
        string module = Path.Combine(_directory, "a b", "src/packets.ts");

        (int code, _, string errors) = await RunAsync([.. args, "--check"]);
        Assert.Equal(1, code);
        Assert.Contains($"  {module} (missing){Environment.NewLine}", errors, StringComparison.Ordinal);
        Assert.Contains($"nxproto {args[0]} --ts \"{args[2]}\"{Environment.NewLine}", errors, StringComparison.Ordinal);
        Assert.Empty(Directory.GetFileSystemEntries(_directory));

        _ = await RunAsync(args);
        (code, string output, errors) = await RunAsync([.. args, "--check"]);
        Assert.Equal((0, ""), (code, errors));
        Assert.Contains("up to date", output, StringComparison.Ordinal);

        await File.AppendAllTextAsync(module, "// changed");
        (code, _, errors) = await RunAsync([.. args, "--check"]);
        Assert.Equal(1, code);
        Assert.Contains($"  {module}{Environment.NewLine}", errors, StringComparison.Ordinal);
        Assert.EndsWith("// changed", await File.ReadAllTextAsync(module), StringComparison.Ordinal);
    }

    private static async Task<(int Code, string Output, string Errors)> RunAsync(params string[] args)
    {
        using StringWriter output = new();
        using StringWriter errors = new();
        int code = await Program.RunAsync(args, output, errors).ConfigureAwait(false);
        return (code, output.ToString(), errors.ToString());
    }
}
