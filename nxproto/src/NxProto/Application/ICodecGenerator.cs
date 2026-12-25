// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Schemas;

namespace NxProto.Application;

/// <summary>
/// Generates packets and their codec for one language.
/// </summary>
public interface ICodecGenerator
{
    /// <summary>Name of the language for people, such as <c>TypeScript</c>.</summary>
    string Language { get; }

    /// <summary>Short name of the language on the command line, such as <c>ts</c>.</summary>
    string Id { get; }

    /// <summary>Returns the files for the given packets, and for the services that use them.</summary>
    IReadOnlyList<GeneratedFile> Generate(IReadOnlyList<PacketSchema> packets, IReadOnlyList<ServiceSchema> services);
}
