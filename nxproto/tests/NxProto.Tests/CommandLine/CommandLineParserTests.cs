// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Application;
using NxProto.CommandLine;
using NxProto.Infrastructure.Generators.C;
using NxProto.Infrastructure.Generators.Rust;
using Xunit;

namespace NxProto.Tests.CommandLine;

public sealed class CommandLineParserTests
{
    private readonly CommandLineParser _parser = new([new CCodecGenerator(), new RustCodecGenerator()]);

    [Fact]
    public void Parse_ReadsContractsTargetsAndOptions()
    {
        CommandLineOptions options = _parser.Parse(["--rust", "gen/rust", "Chat.csproj", "-v", "--c", "gen/c"]);

        Assert.Equal("Chat.csproj", options.ContractsPath);
        Assert.Equal([new CodecTarget("rust", "gen/rust"), new CodecTarget("c", "gen/c")], options.Targets);
        Assert.True(options.Verbose);
        Assert.False(_parser.Parse(["Chat.dll", "--c", "."]).Verbose);
    }

    [Theory]
    [InlineData("with the contracts is missing", "--c", "out")]
    [InlineData("at least one target: --c, --rust", "Chat.csproj")]
    [InlineData("Unknown option '--go'", "Chat.csproj", "--go", "out")]
    [InlineData("Unexpected argument 'B.dll'", "A.dll", "B.dll", "--c", "out")]
    [InlineData("'--c' needs a directory", "Chat.csproj", "--c")]
    [InlineData("'--c' needs a directory", "Chat.csproj", "--c", "--rust", "out")]
    public void Parse_ExplainsWhatIsWrong(string expected, params string[] args)
        => Assert.Contains(expected, Assert.Throws<UsageException>(() => _parser.Parse(args)).Message, StringComparison.Ordinal);

    [Fact]
    public void Help_NamesEveryGenerator()
    {
        Assert.Contains("--c <directory>", _parser.Help, StringComparison.Ordinal);
        Assert.Contains("Generate Rust", _parser.Help, StringComparison.Ordinal);
    }
}
