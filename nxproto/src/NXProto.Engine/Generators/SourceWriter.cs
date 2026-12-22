// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Text;

namespace NXProto.Engine.Generators;

/// <summary>
/// Collects lines of generated code. Lines always end in LF, so that output does not depend on where it is generated.
/// </summary>
internal sealed class SourceWriter
{
    private readonly StringBuilder _text = new();

    /// <summary>Adds text and a line break. The text may have several lines.</summary>
    public SourceWriter Line(string text = "")
    {
        _ = _text.Append(text.ReplaceLineEndings("\n")).Append('\n');
        return this;
    }

    /// <summary>Returns everything added so far, without empty lines at the end.</summary>
    public override string ToString() => _text.ToString().TrimEnd('\n') + "\n";
}
