// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using NxProto.Domain.Wire;

namespace NxProto.Infrastructure.Generators.Python;

/// <summary>
/// Writes the lines that write and read the fields of a packet or structure. Neighbouring numbers go through one call of
/// <c>struct</c>, as a call in Python takes far longer than what it does here.
/// </summary>
internal static class PythonFieldTemplate
{
    private const int LongestLine = 120;

    /// <summary>Returns the statements that write <paramref name="fields"/>.</summary>
    public static IEnumerable<string> Writes(IReadOnlyList<WireField> fields)
    {
        foreach (WireField[] run in RunsOf(fields))
        {
            string[] values = [.. run.Where(f => !f.IsPadding).Select(f => $"self.{PythonNaming.Member(f.Name)}")];
            if (values.Length > 1)
            {
                string line = $"        w.pack(\"{LayoutOf(run)}\", {string.Join(", ", values)})";
                yield return line.Length <= LongestLine ? line
                    : $"        w.pack(\n            \"{LayoutOf(run)}\",\n{string.Join('\n', values.Select(v => $"            {v},"))}\n        )";
                continue;
            }
            yield return "        " + PythonTypeMapper.Write(run[0].Type, values[0]);
            if (run.Length > 1)
            {
                yield return $"        w.skip({run[1].Type.MinimumSize})";
            }
        }
    }

    /// <summary>Returns arguments that read <paramref name="fields"/>. Python evaluates them in the order they are written.</summary>
    public static IEnumerable<string> Reads(IReadOnlyList<WireField> fields)
    {
        foreach (WireField[] run in RunsOf(fields))
        {
            WireField[] values = [.. run.Where(f => !f.IsPadding)];
            for (int i = 0; i < values.Length; i++)
            {
                string read = values.Length > 1
                    ? PythonTypeMapper.FromLayout(values[i].Type, i == 0 ? $"(v := r.unpack(\"{LayoutOf(run)}\"))[0]" : $"v[{i}]")
                    : PythonTypeMapper.Read(values[i].Type);
                string value = values.Length == 1 && run.Length > 1 ? $"r.skip_after({read}, {run[1].Type.MinimumSize})" : read;
                yield return $"            {PythonNaming.Member(values[i].Name)}={value},";
            }
        }
    }

    private static string LayoutOf(WireField[] run) => "<" + string.Concat(run.Select(f => PythonTypeMapper.Layout(f.Type)));

    // Every run starts with a value, and gaps belong to what is in front of them.
    private static List<WireField[]> RunsOf(IReadOnlyList<WireField> fields)
    {
        List<WireField[]> runs = [];
        for (int start = 0; start < fields.Count; start += runs[^1].Length)
        {
            bool hasLayout = PythonTypeMapper.Layout(fields[start].Type) is not null;
            runs.Add([fields[start], .. fields.Skip(start + 1).TakeWhile(f => f.IsPadding || (hasLayout && PythonTypeMapper.Layout(f.Type) is not null))]);
        }
        return runs;
    }
}
