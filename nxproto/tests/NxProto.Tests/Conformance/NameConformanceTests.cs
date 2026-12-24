// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Text.RegularExpressions;
using NxProto.Application;
using NxProto.Domain;
using NxProto.Domain.Contracts;
using NxProto.Domain.Schemas;
using NxProto.Domain.Wire;
using NxProto.Infrastructure.Generators.C;
using NxProto.Infrastructure.Generators.Python;
using NxProto.Infrastructure.Generators.Rust;
using NxProto.Infrastructure.Generators.TypeScript;
using NxProto.Tests.Infrastructure;
using Xunit;

namespace NxProto.Tests.Conformance;

/// <summary>
/// Contracts may use any name. Code generated for names that mean something in a language still has to work, or the
/// generator has to refuse them.
/// </summary>
public sealed partial class NameConformanceTests : WireConformance
{
    // Words of C, C++, Rust, TypeScript, Python, and what generated code itself calls things.
    private const string Words = """
        abstract alignas and and_eq any arguments as asm assert async at auto await become bigint bitand bitor bool
        boolean box break buf buffer buffer_size bytes case catch char char16_t char32_t char8_t class co_await co_return
        co_yield compl concept const const_cast consteval constexpr constinit constructor continue count crate data
        debugger declare decode default delete do double dyn dynamic_cast else encode entries enum equals errno eval
        explicit export extends extern extern_c false final finally float fn for free friend from function gen get goto
        header i if impl implements import in inline instanceof int interface is key keyof length let linux long loop
        macro match message mod module move mut mutable namespace new noexcept not not_eq null nullptr number object of
        offset operator or or_eq override package pkt priv private protected prototype pub public r raw read readonly ref
        register reinterpret_cast require requires restrict return self set short signed size sizeof static static_assert
        static_cast string struct super switch symbol template test this thread_local throw trait true try type typedef
        typeid typename typeof undefined union unix unsafe unsigned unsized use using value values var virtual void
        volatile w wchar_t where while with write xor xor_eq yield
        classmethod cls datetime dataclass def del dict elif except field global integer isinstance lambda len list max min
        nonlocal none packet packets pass print property raise range str timedelta timezone tuple uuid
        """;

    [Fact]
    public async Task C()
    {
        await this.GenerateAsync(new CCodecGenerator());
        _ = await RunAsync("gcc", ["-std=c99", "-Wall", "-Wextra", "-Werror", "-Iinclude", "src/packets.c", "tests/packets_test.c", "-o", "tests/run"]);
        _ = await RunAsync(Path.Combine(Folder, "tests", "run"), []);
        _ = await RunAsync("gcc", ["-std=c99", "-Wall", "-Wextra", "-Werror", "-Iinclude", "-I" + ClientHeaders, "-fsyntax-only", "src/packets_client.c"]);
        _ = await RunAsync("gcc", ["-Wall", "-Wextra", "-Werror", "-include", "errno.h", "-Iinclude", "-fsyntax-only", "src/packets.c", "tests/packets_test.c"]);
        await File.WriteAllTextAsync(Path.Combine(Folder, "header.cpp"), "#include \"include/packets.h\"\n");
        _ = await RunAsync("g++", ["-std=c++20", "-Wall", "-Wextra", "-Werror", "-fsyntax-only", "header.cpp"]);
    }

    [Fact]
    public async Task Rust()
    {
        await this.GenerateAsync(new RustCodecGenerator());
        await File.WriteAllTextAsync(Path.Combine(Folder, "src", "lib.rs"), "pub mod packets;\n");
        _ = await RunAsync("rustc", ["--edition=2021", "-Dwarnings", "--test", "src/lib.rs", "-o", "run"]);
        _ = await RunAsync(Path.Combine(Folder, "run"), []);
    }

    [Fact]
    public async Task TypeScript()
    {
        await this.GenerateAsync(new TypeScriptCodecGenerator());
        string test = Path.Combine(Folder, "tests", "packets.test.ts");
        await File.WriteAllTextAsync(test, (await File.ReadAllTextAsync(test)).Replace("packets.js", "packets.ts", StringComparison.Ordinal));
        _ = await RunAsync("node", ["--no-warnings", "--test", test]);
    }

    [Fact]
    public async Task Python()
    {
        await this.GenerateAsync(new PythonCodecGenerator());
        _ = await RunAsync("python3", ["-W", "error", "-m", "unittest", "tests/test_packets.py"]);
        await this.CheckPythonTypesAsync();
    }

    private async Task GenerateAsync(ICodecGenerator generator)
    {
        WireType text = new WireType.Text();
        WireField[] fields =
            [.. Words.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries).Select(w => new WireField(TypeNames.Member(w), text))];
        WireField[] all = [.. fields.Where(f => f.Name != "Header")];
        PacketSchema words = Packets.Create(
            "Words", 1,
            [
                .. all.Select(f => (f.Name, f.Type)),
                ("Structure", new WireType.Composite("Structure", all)),
                ("Structures", new WireType.Map(text, new WireType.Nullable(new WireType.Composite("Structure", all)))),
                ("Kind", Packets.Enumeration("Kind", [.. Words.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries).Select(TypeNames.Member)])),
                ("Moment", new WireType.Opaque(OpaqueKind.DateTime)),
                ("Zoned", new WireType.Opaque(OpaqueKind.DateTimeOffset)),
                ("Numbers", new WireType.Sequence(Packets.Int32)),
                ("Guid", new WireType.Opaque(OpaqueKind.Guid))
            ]);

        // Every name in the generated code becomes the name of a packet, unless the generator refuses it.
        string code = string.Concat(generator.Generate([words]).Select(f => f.Content));
        List<PacketSchema> packets = [words];
        foreach (string name in Identifier().Matches(code).Select(m => m.Value).Distinct().Where(n => n is not ("Words" or "Structure" or "Kind")))
        {
            PacketSchema packet = Packets.Create(name, (ushort)(packets.Count + 1), ("Id", Packets.Int32), ("Name", text));
            try
            {
                _ = generator.Generate([words, packet]);
                packets.Add(packet);
            }
            catch (InvalidContractException)
            {
            }
        }
        Assert.True(packets.Count > 10);

        foreach (GeneratedFile file in generator.Generate(packets))
        {
            string path = Path.Combine(Folder, file.Path);
            _ = Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            await File.WriteAllTextAsync(path, file.Content).ConfigureAwait(false);
        }
    }

    [GeneratedRegex(@"\b[A-Z][A-Za-z0-9]*[a-z][A-Za-z0-9]*\b")]
    private static partial Regex Identifier();
}
