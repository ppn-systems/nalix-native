// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

namespace NxProto.Infrastructure.Contracts;

/// <summary>
/// Where a packet class declares its opcode: in <c>[PacketOpcode]</c>, or else in a static member with one of these names.
/// </summary>
internal static class OpcodeConvention
{
    /// <summary>Names of the static property, constant or field, the first one found counts.</summary>
    public static IReadOnlyList<string> MemberNames { get; } = ["StaticOpCode", "OpCode", "OpCodeValue", "OPCODE"];

    /// <summary>Returns the first value that is an opcode, or 0 when there is none.</summary>
    public static ushort Choose(IEnumerable<object?> candidates) => candidates.Select(ToOpcode).FirstOrDefault(o => o is not null) ?? 0;

    private static ushort? ToOpcode(object? value) => value switch
    {
        ushort u => u,
        byte b => b,
        sbyte and >= 0 or short and >= 0 or int and >= 0 and <= ushort.MaxValue or uint and <= ushort.MaxValue
            or long and >= 0 and <= ushort.MaxValue or ulong and <= ushort.MaxValue => Convert.ToUInt16(value, null),
        Enum e => ToOpcode(Convert.ChangeType(e, e.GetTypeCode(), null)),
        _ => null
    };
}
