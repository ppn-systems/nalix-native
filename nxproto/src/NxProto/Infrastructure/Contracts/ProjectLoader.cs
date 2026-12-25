// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Text.Json;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Text;

namespace NxProto.Infrastructure.Contracts;

/// <summary>
/// Loads a C# project as the compiler sees it. MSBuild tells how it would call the compiler, without building anything.
/// </summary>
internal sealed class ProjectLoader
{
    private readonly Dictionary<(string Path, string Framework), CSharpCompilation> _loaded = [];

    /// <summary>The projects loaded so far, with their full paths.</summary>
    public IEnumerable<(string Path, CSharpCompilation Compilation)> Loaded => _loaded.Select(p => (p.Key.Path, p.Value));

    /// <summary>Returns the compilation of a project. Projects it refers to are loaded from source, too.</summary>
    /// <exception cref="InvalidOperationException">MSBuild cannot evaluate the project.</exception>
    public Task<CSharpCompilation> LoadAsync(string path, CancellationToken cancellationToken) => LoadAsync(path, null, cancellationToken);

    private async Task<CSharpCompilation> LoadAsync(string path, string? framework, CancellationToken cancellationToken)
    {
        path = Path.GetFullPath(path);
        framework ??= await ChooseFrameworkAsync(path, cancellationToken).ConfigureAwait(false);
        if (!_loaded.TryGetValue((path, framework), out CSharpCompilation? compilation))
        {
            compilation = await CompileAsync(path, framework, cancellationToken).ConfigureAwait(false);
            _loaded.Add((path, framework), compilation);
        }
        return compilation;
    }

    // Only projects with several frameworks need one to be chosen.
    private static async Task<string> ChooseFrameworkAsync(string path, CancellationToken cancellationToken)
    {
        string frameworks = await EvaluateAsync(path, ["-getProperty:TargetFrameworks"], cancellationToken).ConfigureAwait(false);
        return frameworks.Split(';', StringSplitOptions.TrimEntries | StringSplitOptions.RemoveEmptyEntries).LastOrDefault() ?? "";
    }

    private async Task<CSharpCompilation> CompileAsync(string path, string framework, CancellationToken cancellationToken)
    {
        // An output that never exists keeps MSBuild from skipping the call when the project is already built.
        string[] arguments =
        [
            "-target:Compile", "-property:DesignTimeBuild=true", "-property:SkipCompilerExecution=true",
            "-property:ProvideCommandLineArgs=true", "-property:BuildProjectReferences=false",
            "-property:NonExistentFile=__never__",
            "-getItem:CscCommandLineArgs", "-getItem:ReferencePath",
            .. framework.Length > 0 ? [$"-property:TargetFramework={framework}"] : Array.Empty<string>()
        ];
        using JsonDocument result = JsonDocument.Parse(await EvaluateAsync(path, arguments, cancellationToken).ConfigureAwait(false));
        JsonElement items = result.RootElement.GetProperty("Items");

        if (items.GetProperty("CscCommandLineArgs").GetArrayLength() == 0)
        {
            throw new InvalidOperationException($"MSBuild does not tell how to compile '{path}'.");
        }

        CSharpCommandLineArguments command = CSharpCommandLineParser.Default.Parse(
            items.GetProperty("CscCommandLineArgs").EnumerateArray().Select(item => ReadText(item, "Identity")),
            Path.GetDirectoryName(path),
            sdkDirectory: null);

        Dictionary<string, JsonElement> projects = items.GetProperty("ReferencePath").EnumerateArray()
            .Where(item => ReadText(item, "MSBuildSourceProjectFile").EndsWith(".csproj", StringComparison.OrdinalIgnoreCase))
            .ToDictionary(item => Path.GetFileName(ReadText(item, "Identity")), StringComparer.OrdinalIgnoreCase);
        List<MetadataReference> references = [];
        foreach (CommandLineReference reference in command.MetadataReferences)
        {
            references.Add(projects.TryGetValue(Path.GetFileName(reference.Reference), out JsonElement project)
                ? await ReferToAsync(project, reference.Properties, cancellationToken).ConfigureAwait(false)
                : MetadataReference.CreateFromFile(reference.Reference, reference.Properties));
        }

        // Without it, documentation counts as an ordinary comment in projects that write no documentation file.
        CSharpParseOptions options = command.ParseOptions.WithDocumentationMode(DocumentationMode.Parse);
        List<SyntaxTree> sources = [];
        foreach (CommandLineSourceFile file in command.SourceFiles)
        {
            using FileStream stream = File.OpenRead(file.Path);
            sources.Add(CSharpSyntaxTree.ParseText(
                SourceText.From(stream, command.Encoding), options, file.Path, cancellationToken));
        }
        return CSharpCompilation.Create(
            command.CompilationName ?? Path.GetFileNameWithoutExtension(path),
            sources,
            references,
            command.CompilationOptions.WithMetadataImportOptions(MetadataImportOptions.All));
    }

    private async Task<MetadataReference> ReferToAsync(
        JsonElement project, MetadataReferenceProperties properties, CancellationToken cancellationToken)
    {
        // Such as "TargetFramework=net10.0", when the project has several frameworks.
        string framework = ReadText(project, "SetTargetFramework").Split('=').ElementAtOrDefault(1) ?? "";
        CSharpCompilation compilation = await LoadAsync(ReadText(project, "MSBuildSourceProjectFile"), framework, cancellationToken)
            .ConfigureAwait(false);
        return compilation.ToMetadataReference(properties.Aliases, properties.EmbedInteropTypes);
    }

    private static Task<string> EvaluateAsync(string path, string[] arguments, CancellationToken cancellationToken)
        => DotnetCommand.RunAsync(
            Path.GetDirectoryName(path)!,
            // One process: others would stay for the next build and keep the output open, so that it never ends.
            ["msbuild", path, "-nologo", "-verbosity:quiet", "-maxCpuCount:1", "-nodeReuse:false", .. arguments],
            cancellationToken);

    private static string ReadText(JsonElement item, string name)
        => item.TryGetProperty(name, out JsonElement value) ? value.GetString() ?? "" : "";
}
