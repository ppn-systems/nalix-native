// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Domain.Wire;

/// <summary>
/// A value of an enumeration that has a name.
/// </summary>
/// <param name="Name">Name in C#.</param>
/// <param name="Value">The number that travels.</param>
/// <param name="Summary">What the contract says about it, in one line; empty when it says nothing.</param>
public sealed record WireEnumValue(string Name, Int128 Value, string Summary = "");
