// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

using System.Xml;
using System.Xml.Linq;
using Microsoft.CodeAnalysis;

namespace NxProto.Infrastructure.Contracts;

/// <summary>
/// Reads the documentation of contracts, for the generated code to repeat it.
/// </summary>
internal static class Documentation
{
    /// <summary>Returns the summary of a type or member as plain text in one line, or an empty text.</summary>
    public static string Summarize(ISymbol symbol)
    {
        string? xml = symbol.GetDocumentationCommentXml();
        if (string.IsNullOrWhiteSpace(xml))
        {
            return "";
        }
        try
        {
            XElement? summary = XElement.Parse($"<doc>{xml}</doc>", LoadOptions.PreserveWhitespace).Descendants("summary").FirstOrDefault();
            string text = summary is null ? "" : string.Concat(summary.Nodes().Select(ToText));
            return string.Join(' ', text.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries));
        }
        catch (XmlException)
        {
            return ""; // the compiler warns about it, and no code depends on it
        }
    }

    private static string ToText(XNode node) => node switch
    {
        XText text => text.Value,
        XElement { Name.LocalName: "para" or "br" } paragraph => $" {string.Concat(paragraph.Nodes().Select(ToText))} ",
        XElement { HasElements: false, Value: "" } reference => NameIn(reference),
        XElement element => string.Concat(element.Nodes().Select(ToText)),
        _ => ""
    };

    // References look like "T:App.Packets.LoginReply" or "M:App.Room.Join(System.Int32)", words like langword="null".
    private static string NameIn(XElement reference)
    {
        if (reference.Attribute("cref")?.Value is not { } target)
        {
            return reference.Attributes().FirstOrDefault()?.Value ?? "";
        }
        string name = target[(target.IndexOf(':', StringComparison.Ordinal) + 1)..].Split('(')[0];
        return name[(name.LastIndexOf('.') + 1)..].Split('`')[0];
    }
}
