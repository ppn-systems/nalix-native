// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Domain.Contracts;

/// <summary>
/// Names the structures of the generated code after the C# types they come from.
/// </summary>
internal static class TypeNames
{
    /// <summary>Returns <c>PageOfItem</c> for <c>Page&lt;Item&gt;</c>, and for a tuple <c>Int32StringTuple</c>.</summary>
    public static string Of(ContractType type)
    {
        string[] arguments = [.. type.Arguments.Select(Of)];
        return type.FullName switch
        {
            ContractType.Tuple => string.Concat(arguments) + "Tuple",
            ContractType.Array => arguments[0] + "Array",
            "System.Nullable" => "Optional" + arguments[0],
            _ when arguments.Length > 0 => $"{type.Name}Of{string.Join("And", arguments)}",
            _ => type.Name
        };
    }

    /// <summary>Returns a member name in Pascal case: <c>Score</c> for <c>_score</c>.</summary>
    public static string Member(string name)
    {
        string trimmed = name.TrimStart('_');
        return trimmed.Length == 0 ? name : char.ToUpperInvariant(trimmed[0]) + trimmed[1..];
    }

    /// <summary>Returns the name of a service: <c>Chat</c> for the interface <c>IChat</c>.</summary>
    public static string Service(string name) => name is ['I', _, ..] && char.IsUpper(name[1]) ? name[1..] : name;

    /// <summary>Returns the name of a call: <c>Login</c> for the method <c>LoginAsync</c>.</summary>
    public static string Call(string name)
        => Member(name.Length > "Async".Length && name.EndsWith("Async", StringComparison.Ordinal) ? name[..^"Async".Length] : name);
}
