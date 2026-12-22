// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NXProto.Core.Contracts;
using NXProto.Engine.Generators.C;
using NXProto.Engine.Generators.Rust;
using NXProto.Engine.Generators.TypeScript;

namespace NXProto.Engine.Generators;

/// <summary>
/// Finds code generators by the name or an alias of their language.
/// </summary>
public sealed class GeneratorFactory : IGeneratorFactory
{
    private readonly IReadOnlyList<ICodeGenerator> _generators;

    /// <summary>Creates a factory with the built-in generators.</summary>
    public GeneratorFactory() : this([new CGenerator(), new RustGenerator(), new TypeScriptGenerator()]) { }

    /// <summary>Creates a factory with the given generators.</summary>
    public GeneratorFactory(IEnumerable<ICodeGenerator> generators)
    {
        ArgumentNullException.ThrowIfNull(generators);
        _generators = [.. generators];
    }

    /// <inheritdoc/>
    public ICodeGenerator? GetGenerator(string language)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(language);
        string name = language.Trim();
        return _generators.FirstOrDefault(g => g.Aliases.Prepend(g.LanguageName).Contains(name, StringComparer.OrdinalIgnoreCase));
    }

    /// <inheritdoc/>
    public IReadOnlyCollection<ICodeGenerator> GetAllGenerators() => _generators;
}
