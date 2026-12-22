// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NXProto.Core.Constants;

/// <summary>
/// Full names of the Nalix attributes that mark serialized members.
/// Decoupled from runtime assemblies so the analyzer can parse any Nalix contract version.
/// </summary>
public static class ContractMetadata
{
    public const string SerializeOrderAttribute = "Nalix.Abstractions.Serialization.SerializeOrderAttribute";
    public const string SerializeHeaderAttribute = "Nalix.Abstractions.Serialization.SerializeHeaderAttribute";
    public const string SerializeIgnoreAttribute = "Nalix.Abstractions.Serialization.SerializeIgnoreAttribute";
}
