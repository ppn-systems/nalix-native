// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Infrastructure.Contracts;

/// <summary>
/// Attributes of Nalix that contracts are recognized by. They are matched by simple name, so that contracts of any Nalix
/// version can be read, also when its assemblies are missing.
/// </summary>
internal static class NalixAttributes
{
    public const string Packet = "Packet";
    public const string PacketOpcode = "PacketOpcode";
    public const string SerializeHeader = "SerializeHeader";
    public const string SerializeOrder = "SerializeOrder";
    public const string SerializeIgnore = "SerializeIgnore";

    /// <summary>Whether a type name is that of <paramref name="attribute"/>, with or without the suffix.</summary>
    public static bool Is(string? typeName, string attribute) => typeName == attribute || typeName == attribute + "Attribute";
}
