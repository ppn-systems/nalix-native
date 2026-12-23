// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Text;

namespace NxProto.Infrastructure.Generators;

/// <summary>
/// Turns the Pascal case names of contracts into those of other languages.
/// </summary>
internal static class CaseStyle
{
    /// <summary>Returns <c>http_port2</c> for <c>HTTPPort2</c>.</summary>
    public static string Snake(string name)
    {
        StringBuilder text = new(name.Length + 4);
        for (int i = 0; i < name.Length; i++)
        {
            bool startsWord = i > 0 && char.IsUpper(name[i]) && name[i - 1] != '_'
                && (!char.IsUpper(name[i - 1]) || (i + 1 < name.Length && char.IsLower(name[i + 1])));
            if (startsWord)
            {
                _ = text.Append('_');
            }
            _ = text.Append(char.ToLowerInvariant(name[i]));
        }
        return text.ToString();
    }

    /// <summary>Returns <c>httpPort</c> for <c>HttpPort</c>.</summary>
    public static string Camel(string name) => char.ToLowerInvariant(name[0]) + name[1..];
}
