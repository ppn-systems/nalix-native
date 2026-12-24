// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using Microsoft.CodeAnalysis;

namespace NxProto.Infrastructure.Contracts;

/// <summary>
/// Attributes of Nalix that contracts are recognized by. They are matched by simple name, so that contracts of any Nalix
/// version can be read.
/// </summary>
internal static class NalixAttributes
{
    public const string Packet = "Packet";
    public const string PacketOpcode = "PacketOpcode";
    public const string RpcService = "RpcService";
    public const string GenerateFormatter = "GenerateFormatter";
    public const string SerializeDynamicSize = "SerializeDynamicSize";
    public const string SerializeHeader = "SerializeHeader";
    public const string SerializeOrder = "SerializeOrder";
    public const string SerializeIgnore = "SerializeIgnore";

    /// <summary>Returns the attribute of a type or member, or null when it has none of that name.</summary>
    public static AttributeData? Find(ISymbol symbol, string attribute)
        => symbol.GetAttributes().FirstOrDefault(a => a.AttributeClass?.Name is { } name && (name == attribute || name == attribute + "Attribute"));

    /// <summary>Returns the order an attribute gives a member, as a number or as a member of the enum PacketHeaderOffset.</summary>
    public static int? FindOrder(ISymbol symbol, string attribute) => Find(symbol, attribute) is { } data
        ? data.ConstructorArguments.FirstOrDefault().Value is { } order ? Convert.ToInt32(order, null) : 0
        : null;
}
